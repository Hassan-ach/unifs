use std::sync::Arc;

use unifs_provider_api::CancelFlag;
use unifs_storage::{NoProgress, OperationId, Providers};
use unifs_types::{NodeStatus, VaultOp};

use crate::commit::commit_ops;
use crate::error::AppError;
use crate::journal_codec;
use crate::state::CoreState;
use crate::storage_adapters::{CancelRetry, CapturedCommit, DbStoragePorts};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RecoveryReport {
    pub reservations_released: u64,
    pub uploads_rolled_back: u64,
    pub deletes_resumed: u64,
    pub relocations_recovered: u64,
}

fn operation_from_request(request: unifs_types::RequestId) -> OperationId {
    OperationId::from_bytes(request.wire_bytes())
}

async fn rollback_upload(
    state: &mut CoreState,
    operation_id: OperationId,
    record: &unifs_storage::JournalRecord,
) -> Result<(), AppError> {
    let unifs_storage::JournalRecord::Upload(journal) = record else {
        return Ok(());
    };
    let referenced: Vec<_> =
        state.db.projection()?.parts.into_iter().map(|part| part.provider_object_id).collect();
    let mut failure = None;
    for part in &journal.parts {
        if let Some(object_id) = &part.provider_object_id {
            if referenced.contains(object_id) {
                continue;
            }
            let provider = state.provider(part.plan.account_id)?;
            if let Err(error) = provider.delete_object(object_id).await {
                failure = Some(AppError::Provider(error));
            }
        }
    }
    if let Some(error) = failure {
        return Err(error);
    }
    let request =
        unifs_types::RequestId::from_uuid(uuid::Uuid::from_bytes(*operation_id.as_bytes()));
    state.db.release_transaction(request)?;
    if let Some(entry) = state.db.journal_entry(request)? {
        if entry.state == unifs_db::JournalState::Pending {
            state.db.mark_journal_applied(request, entry.updated_at)?;
        }
    }
    let node_lookup = state.db.node(journal.file_id)?;
    if let Some(node) = node_lookup {
        if node.record.status == NodeStatus::Pending {
            if let Err(cleanup) =
                commit_ops(state, vec![VaultOp::NodeDeleted { node_id: journal.file_id }]).await
            {
                tracing::warn!(
                    node_id = %journal.file_id,
                    code = %cleanup.code(),
                    "rollback cleanup failed"
                );
            }
        }
    }
    Ok(())
}

async fn recover_relocation(
    state: &mut CoreState,
    operation_id: OperationId,
    record: &unifs_storage::JournalRecord,
) -> Result<(), AppError> {
    let unifs_storage::JournalRecord::Relocation(journal) = record else {
        return Ok(());
    };
    let referenced =
        state.db.projection()?.parts.iter().map(|part| part.cloud_object_name).collect::<Vec<_>>();
    let committed = journal.segments.iter().enumerate().any(|(index, _)| {
        crate::migration::object_name(operation_id, u32::try_from(index).unwrap_or(u32::MAX))
            .map(|name| referenced.contains(&name))
            .unwrap_or(false)
    });
    if !committed
        && matches!(
            journal.state,
            unifs_storage::RelocationState::Planned
                | unifs_storage::RelocationState::Reserved
                | unifs_storage::RelocationState::Copied
                | unifs_storage::RelocationState::Verified
        )
    {
        let mut failure = None;
        for (index, segment) in journal.segments.iter().enumerate() {
            let name = crate::migration::object_name(
                operation_id,
                u32::try_from(index).map_err(|_| AppError::InvalidErrorCode)?,
            )?;
            let provider = state.provider(segment.account_id)?;
            let location = provider.ensure_location(unifs_provider_api::LocationKind::Data).await?;
            let object = unifs_provider_api::ObjectName::from_bytes(name.to_lower_hex().as_bytes())
                .map_err(AppError::Provider)?;
            for object in provider.find_by_name(&location, &object).await? {
                if let Err(error) = provider
                    .delete_object(
                        &unifs_types::ProviderObjectId::parse_bytes(&object.provider_object_id)
                            .map_err(AppError::Types)?,
                    )
                    .await
                {
                    failure = Some(AppError::Provider(error));
                }
            }
        }
        if let Some(error) = failure {
            return Err(error);
        }
    }
    let request =
        unifs_types::RequestId::from_uuid(uuid::Uuid::from_bytes(*operation_id.as_bytes()));
    state.db.release_transaction(request)?;
    if let Some(entry) = state.db.journal_entry(request)? {
        if entry.state == unifs_db::JournalState::Pending {
            state.db.mark_journal_applied(request, entry.updated_at)?;
        }
    }
    Ok(())
}

async fn resume_delete(state: &mut CoreState, operation_id: OperationId) -> Result<(), AppError> {
    let provider_list: Vec<(unifs_types::AccountId, Arc<dyn unifs_provider_api::StorageProvider>)> =
        state
            .accounts
            .iter()
            .filter_map(|(account_id, runtime)| {
                runtime.provider.as_ref().map(|provider| (*account_id, Arc::clone(provider)))
            })
            .collect();
    let provider_refs: Vec<(unifs_types::AccountId, &dyn unifs_provider_api::StorageProvider)> =
        provider_list.iter().map(|(id, provider)| (*id, provider.as_ref())).collect();
    let providers = Providers::new(provider_refs);
    let commit = CapturedCommit::default();
    let retry = CancelRetry { cancel: CancelFlag::new() };
    let outcome = {
        let db_holder = std::sync::Mutex::new(&mut state.db);
        let storage = DbStoragePorts::new(&db_holder, Arc::clone(&state.clock));
        let ports = unifs_storage::DeletePorts {
            journal: &storage,
            clock: state.clock.as_ref(),
            rng: &mut state.rng,
            commit: &commit,
            progress: &NoProgress,
            retry: &retry,
        };
        unifs_storage::resume_delete(
            operation_id,
            unifs_support::RetryPolicy::from(&state.config),
            ports,
            &providers,
        )
        .await
    };
    let mut outcome = outcome?;
    if state.db.node(outcome.file_id)?.is_some() {
        commit_ops(state, vec![VaultOp::NodeDeleted { node_id: outcome.file_id }]).await?;
    }
    let at = state.clock.now()?;
    {
        let db_holder = std::sync::Mutex::new(&mut state.db);
        let storage = DbStoragePorts::new(&db_holder, Arc::clone(&state.clock));
        unifs_storage::finish_delete(&mut outcome.journal, &storage, at)?;
    }
    Ok(())
}

async fn roll_forward_upload(
    state: &mut CoreState,
    journal: &unifs_storage::UploadJournal,
) -> Result<(), AppError> {
    let Some(node) = state.db.node(journal.file_id)? else {
        return Ok(());
    };
    if node.record.status != NodeStatus::Pending {
        return Ok(());
    }
    let mut parts = Vec::new();
    for part in &journal.parts {
        let (Some(provider_object_id), Some(cloud_object_name), Some(app_hash)) =
            (part.provider_object_id.clone(), part.cloud_object_name, part.app_hash.clone())
        else {
            return Ok(());
        };
        parts.push(unifs_types::PartRecord {
            file_id: journal.file_id,
            part_index: part.plan.part_index,
            byte_offset: part.plan.byte_offset,
            byte_length: part.plan.byte_length,
            account_id: part.plan.account_id,
            provider_object_id,
            cloud_object_name,
            provider_hash: part.provider_hash.clone(),
            app_hash: Some(app_hash),
            provider_modified_at: part.provider_modified_at.clone().unwrap_or_else(|| {
                unifs_types::ProviderTimestamp::from_provider_string(String::new())
            }),
            status: unifs_types::PartStatus::Verified,
        });
    }
    let mut operations = Vec::new();
    if !parts.is_empty() {
        operations.push(VaultOp::PartsSet { file_id: journal.file_id, parts });
    }
    operations.push(VaultOp::NodeUpdated {
        node_id: journal.file_id,
        patch: unifs_types::NodeRecordPatch {
            stored_size_bytes: Some(Some(journal.stored_size)),
            status: Some(NodeStatus::Complete),
            modified_at: Some(state.clock.now()?),
            ..unifs_types::NodeRecordPatch::default()
        },
    });
    commit_ops(state, operations).await?;
    Ok(())
}

pub(crate) async fn recover_interrupted(state: &mut CoreState) -> Result<RecoveryReport, AppError> {
    state.session_state()?;
    let mut report = RecoveryReport {
        reservations_released: state.db.release_orphaned_reservations()?,
        ..RecoveryReport::default()
    };
    let entries = state.db.journal_entries(None)?;
    for entry in entries {
        if entry.state == unifs_db::JournalState::Applied
            && entry.kind == unifs_db::JournalKind::Upload
        {
            if let Ok(unifs_storage::JournalRecord::Upload(journal)) =
                journal_codec::decode(&entry.payload)
            {
                if matches!(
                    journal.state,
                    unifs_storage::UploadState::VaultCommitted
                        | unifs_storage::UploadState::Complete
                ) {
                    roll_forward_upload(state, &journal).await?;
                }
            }
            continue;
        }
        if entry.state != unifs_db::JournalState::Pending {
            continue;
        }
        if !matches!(
            entry.kind,
            unifs_db::JournalKind::Upload
                | unifs_db::JournalKind::Delete
                | unifs_db::JournalKind::Migration
        ) {
            continue;
        }
        let record = match journal_codec::decode(&entry.payload) {
            Ok(record) => record,
            Err(error) => {
                tracing::warn!(code = %error.code(), "journal entry could not be decoded");
                state.db.release_transaction(entry.operation_id)?;
                state.db.mark_journal_failed(entry.operation_id, entry.updated_at)?;
                continue;
            }
        };
        match &record {
            unifs_storage::JournalRecord::Upload(journal)
                if !matches!(
                    journal.state,
                    unifs_storage::UploadState::VaultCommitted
                        | unifs_storage::UploadState::Complete
                ) =>
            {
                rollback_upload(state, operation_from_request(entry.operation_id), &record).await?;
                report.uploads_rolled_back = report.uploads_rolled_back.saturating_add(1);
            }
            unifs_storage::JournalRecord::Delete(_) => {
                resume_delete(state, operation_from_request(entry.operation_id)).await?;
                report.deletes_resumed = report.deletes_resumed.saturating_add(1);
            }
            unifs_storage::JournalRecord::Relocation(_journal) => {
                recover_relocation(state, operation_from_request(entry.operation_id), &record)
                    .await?;
                report.relocations_recovered = report.relocations_recovered.saturating_add(1);
            }
            _ => {}
        }
    }
    Ok(report)
}

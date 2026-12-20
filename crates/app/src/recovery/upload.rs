use std::sync::Arc;

use crypto::{ContainerHeader, KeyPurpose};
use storage::{OperationId, Providers, RetryPolicy};
use types::{NodeStatus, VaultOp};

use crate::commit::{apply_record, commit_ops, decode_limits, load_store, update_sync_state};
use crate::error::AppError;
use crate::journal_codec;
use crate::state::CoreState;
use crate::storage_adapters::{CleanupRetry, DbStoragePorts};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UploadCommitOutcome {
    Committed,
    Absent,
}

pub(crate) fn load_upload_journal(
    state: &CoreState,
    operation: OperationId,
) -> Result<Option<storage::UploadJournal>, AppError> {
    let request = types::RequestId::from_uuid(uuid::Uuid::from_bytes(*operation.as_bytes()));
    let Some(entry) = state.db.journal_entry(request)? else {
        return Ok(None);
    };
    match journal_codec::decode(&entry.payload)? {
        storage::JournalRecord::Upload(journal) => Ok(Some(journal)),
        _ => Ok(None),
    }
}

pub(crate) async fn resolve_upload_commit(
    state: &mut CoreState,
    operation: OperationId,
) -> Result<UploadCommitOutcome, AppError> {
    let Some(journal) = load_upload_journal(state, operation)? else {
        return Ok(UploadCommitOutcome::Absent);
    };
    let Some(record_name) = journal.vault_commit_record.as_deref() else {
        return Ok(UploadCommitOutcome::Absent);
    };
    resolve_commit_record(state, record_name).await
}

pub(crate) async fn resolve_commit_record(
    state: &mut CoreState,
    record_name: &str,
) -> Result<UploadCommitOutcome, AppError> {
    let store = load_store(state).await?;
    let candidates = store.change_records().await?;
    let Some(candidate) =
        candidates.iter().find(|candidate| candidate.name.to_string() == record_name)
    else {
        return Ok(UploadCommitOutcome::Absent);
    };
    let winner = sync::select_revision_winner(&candidates, candidate.name.revision());
    let is_winner = winner.as_ref().is_some_and(|winner| {
        winner.object.provider_object_id == candidate.object.provider_object_id
    });
    if !is_winner {
        store.delete(&candidate.object).await?;
        return Ok(UploadCommitOutcome::Absent);
    }
    let bytes = store.download(&candidate.object).await?;
    let header = ContainerHeader::decode(&bytes)?;
    let key_version = header.key_version();
    let keys = state.load_keys()?;
    let key = keys.key_for_version(KeyPurpose::Vault, key_version)?;
    let vault_id = state.session_state()?.vault_id();
    let record = vault::decode_change_record(
        &candidate.name,
        key,
        key_version,
        vault_id,
        &bytes,
        &decode_limits(state),
    )?;
    apply_record(state, &record)?;
    state.applied.record(record.revision, candidate.name)?;
    update_sync_state(state, record.revision)?;
    Ok(UploadCommitOutcome::Committed)
}

async fn cleanup_journal(
    state: &CoreState,
    journal: &storage::UploadJournal,
) -> Result<(), AppError> {
    let referenced: Vec<_> =
        state.db.projection()?.parts.into_iter().map(|part| part.provider_object_id).collect();
    let providers = crate::files::providers(state)?;
    let entries: Vec<_> =
        providers.iter().map(|(account_id, provider)| (*account_id, provider.as_ref())).collect();
    let provider_port = Providers::new(entries);
    let policy = RetryPolicy::from(&state.config);
    let mut rng = state.rng.clone();
    let retry = CleanupRetry;
    storage::cleanup_upload(journal, &provider_port, &referenced, &policy, &mut rng, &retry)
        .await?;
    Ok(())
}

pub(super) async fn rollback_upload(
    state: &mut CoreState,
    operation_id: OperationId,
    record: &storage::JournalRecord,
) -> Result<(), AppError> {
    let storage::JournalRecord::Upload(journal) = record else {
        return Ok(());
    };
    cleanup_journal(state, journal).await?;
    let request = types::RequestId::from_uuid(uuid::Uuid::from_bytes(*operation_id.as_bytes()));
    state.db.release_transaction(request)?;
    if let Some(entry) = state.db.journal_entry(request)? {
        if entry.state == db::JournalState::Pending {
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

pub(super) async fn sweep_rolled_back_upload(
    state: &mut CoreState,
    journal: &storage::UploadJournal,
) -> Result<(), AppError> {
    if journal.vault_commit_record.is_none() {
        cleanup_journal(state, journal).await?;
    }
    let Some(node) = state.db.node(journal.file_id)? else {
        return Ok(());
    };
    if node.record.status != NodeStatus::Pending {
        return Ok(());
    }
    if let Err(cleanup) =
        commit_ops(state, vec![VaultOp::NodeDeleted { node_id: journal.file_id }]).await
    {
        tracing::warn!(
            node_id = %journal.file_id,
            code = %cleanup.code(),
            "rollback cleanup failed"
        );
    }
    Ok(())
}

pub(super) async fn roll_forward_upload(
    state: &mut CoreState,
    journal: &storage::UploadJournal,
) -> Result<(), AppError> {
    complete_upload_node(state, journal).await?;
    let storage = DbStoragePorts::new(state.db.clone(), Arc::clone(&state.clock));
    let at = state.clock.now()?;
    let mut finished = journal.clone();
    storage::finish_upload(&mut finished, &storage, &storage, at)?;
    Ok(())
}

async fn complete_upload_node(
    state: &mut CoreState,
    journal: &storage::UploadJournal,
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
            return Err(AppError::Storage(storage::Error::UploadIncomplete {
                confirmed: part.confirmed_offset,
                total: part.plan.byte_length,
            }));
        };
        parts.push(types::PartRecord {
            file_id: journal.file_id,
            part_index: part.plan.part_index,
            byte_offset: part.plan.byte_offset,
            byte_length: part.plan.byte_length,
            account_id: part.plan.account_id,
            provider_object_id,
            cloud_object_name,
            provider_hash: part.provider_hash.clone(),
            app_hash: Some(app_hash),
            provider_modified_at: part
                .provider_modified_at
                .clone()
                .unwrap_or_else(|| types::ProviderTimestamp::from_provider_string(String::new())),
            status: types::PartStatus::Verified,
        });
    }
    let mut operations = Vec::new();
    if !parts.is_empty() {
        operations.push(VaultOp::PartsSet { file_id: journal.file_id, parts });
    }
    operations.push(VaultOp::NodeUpdated {
        node_id: journal.file_id,
        patch: types::NodeRecordPatch {
            stored_size_bytes: Some(Some(journal.stored_size)),
            status: Some(NodeStatus::Complete),
            modified_at: Some(state.clock.now()?),
            ..types::NodeRecordPatch::default()
        },
    });
    commit_ops(state, operations).await?;
    crate::commit::after_commit(state).await;
    Ok(())
}

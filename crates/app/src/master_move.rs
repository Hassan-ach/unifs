use std::sync::Arc;

use protocol::CommandResult;
use provider_api::{CancelFlag, ObjectInfo, ObjectName};
use tokio::sync::Mutex;
use types::{AccountId, AccountRecordPatch, AccountRole, RequestId, VaultOp};

use crate::commit::{commit_ops, load_store, now};
use crate::envelope_guard::record_envelope_revision;
use crate::error::AppError;
use crate::objects::VaultStore;
use crate::state::{CoreState, KeyJournal};

fn object_name(name: &[u8]) -> Result<ObjectName, AppError> {
    ObjectName::from_bytes(name).map_err(AppError::Provider)
}

fn provably_identical(candidate: &ObjectInfo, source: &ObjectInfo) -> bool {
    if candidate.size != source.size {
        return false;
    }
    match (&candidate.checksum, &source.checksum) {
        (Some(candidate_hash), Some(source_hash)) => candidate_hash == source_hash,
        _ => false,
    }
}

async fn copy_object(
    source: &VaultStore,
    target: &VaultStore,
    object: &ObjectInfo,
    recovery: bool,
) -> Result<(), AppError> {
    let name = object_name(&object.name)?;
    let location = if recovery { &target.recovery_location } else { &target.vault_location };
    let existing = target.provider.find_by_name(location, &name).await?;
    if existing.iter().any(|candidate| provably_identical(candidate, object)) {
        return Ok(());
    }
    let bytes = source.download(object).await?;
    for candidate in &existing {
        target.delete(candidate).await?;
    }
    let uploaded = if recovery {
        target
            .upload_recovery_object(
                std::str::from_utf8(&object.name).map_err(|_| AppError::VaultCorrupt)?,
                &bytes,
            )
            .await?
    } else {
        target
            .upload_vault_object(
                std::str::from_utf8(&object.name).map_err(|_| AppError::VaultCorrupt)?,
                &bytes,
            )
            .await?
    };
    if uploaded.size != object.size {
        return Err(AppError::VaultCorrupt);
    }
    let expected = storage::md5_hash(&bytes);
    if let Some(checksum) = &uploaded.checksum {
        if checksum != &expected {
            return Err(AppError::VaultCorrupt);
        }
    }
    Ok(())
}

async fn mirror_all(source: &VaultStore, target: &VaultStore) -> Result<Vec<ObjectInfo>, AppError> {
    let mut mirrored = Vec::new();
    for object in source.list_vault().await? {
        copy_object(source, target, &object, false).await?;
        mirrored.push(object);
    }
    for object in source.list_recovery().await? {
        copy_object(source, target, &object, true).await?;
        mirrored.push(object);
    }
    Ok(mirrored)
}

async fn mirror_and_drain(
    source: &VaultStore,
    target: &VaultStore,
    cancel: &CancelFlag,
) -> Result<(), AppError> {
    for _ in 0..3 {
        let mirrored = mirror_all(source, target).await?;
        if cancel.is_cancelled() {
            return Err(AppError::OperationCancelled);
        }
        if mirrored.is_empty() {
            return Ok(());
        }
        for object in &mirrored {
            if cancel.is_cancelled() {
                return Err(AppError::OperationCancelled);
            }
            source.delete(object).await?;
        }
    }
    Err(AppError::MasterMoveUnavailable)
}

pub(crate) struct MasterMoveStart {
    request_id: RequestId,
    account_id: AccountId,
    target: AccountId,
    source_store: VaultStore,
    target_store: VaultStore,
    journal: KeyJournal,
}

async fn prepare_move(
    state: &mut CoreState,
    request_id: RequestId,
    account_id: AccountId,
) -> Result<MasterMoveStart, AppError> {
    state.session_state()?;
    if state
        .db
        .journal_entries(Some(db::JournalKind::MasterAccountMove))?
        .iter()
        .any(|entry| entry.state == db::JournalState::Pending)
    {
        return Err(AppError::OperationInProgress);
    }
    let source_record = state.db.account(account_id)?.ok_or(AppError::AccountNotFound)?;
    if source_record.role != AccountRole::Master {
        return Err(AppError::MasterMoveUnavailable);
    }
    let target = state
        .accounts
        .iter()
        .filter(|(id, runtime)| **id != account_id && runtime.provider.is_some())
        .filter(|(_, runtime)| runtime.record.status == types::AccountStatus::Active)
        .map(|(id, _)| *id)
        .min()
        .ok_or(AppError::MasterMoveUnavailable)?;
    let source_store = load_store(state).await?;
    let target_provider = state.provider(target)?;
    let target_vault = state.ensure_location(target, provider_api::LocationKind::Vault).await?;
    let target_recovery =
        state.ensure_location(target, provider_api::LocationKind::Recovery).await?;
    let target_store = VaultStore {
        provider: target_provider,
        vault_location: target_vault,
        recovery_location: target_recovery,
        max_object_bytes: crate::commit::object_limit(state),
    };
    if state.db.projection()?.parts.iter().any(|part| part.account_id == account_id) {
        return Err(AppError::MasterMoveUnavailable);
    }
    state.persist_key_journal(
        request_id,
        db::JournalKind::MasterAccountMove,
        &format!("started:{target}"),
        &[],
    )?;
    state.master_move_in_progress = true;
    Ok(MasterMoveStart {
        request_id,
        account_id,
        target,
        source_store,
        target_store,
        journal: state.key_journal(),
    })
}

async fn copy_all(start: &MasterMoveStart) -> Result<(), AppError> {
    mirror_all(&start.source_store, &start.target_store).await?;
    start.journal.persist(
        start.request_id,
        db::JournalKind::MasterAccountMove,
        "copied",
        &[],
        &[],
    )?;
    Ok(())
}

async fn commit_roles(state: &mut CoreState, start: &MasterMoveStart) -> Result<(), AppError> {
    commit_ops(
        state,
        vec![
            VaultOp::AccountUpdated {
                account_id: start.account_id,
                patch: AccountRecordPatch {
                    role: Some(AccountRole::Secondary),
                    ..AccountRecordPatch::default()
                },
            },
            VaultOp::AccountUpdated {
                account_id: start.target,
                patch: AccountRecordPatch {
                    role: Some(AccountRole::Master),
                    ..AccountRecordPatch::default()
                },
            },
        ],
    )
    .await?;
    crate::commit::after_commit(state).await;
    if let Some(runtime) = state.accounts.get_mut(&start.account_id) {
        runtime.record.role = AccountRole::Secondary;
    }
    if let Some(runtime) = state.accounts.get_mut(&start.target) {
        runtime.record.role = AccountRole::Master;
    }
    state.persist_key_journal(
        start.request_id,
        db::JournalKind::MasterAccountMove,
        "roles_committed",
        &[],
    )?;
    Ok(())
}

async fn mirror_and_delete(start: &MasterMoveStart, cancel: &CancelFlag) -> Result<(), AppError> {
    mirror_and_drain(&start.source_store, &start.target_store, cancel).await
}

async fn finish_move(
    state: &mut CoreState,
    start: MasterMoveStart,
) -> Result<CommandResult, AppError> {
    state.master_move_in_progress = false;
    let result = crate::accounts::finish_removal(state, start.account_id).await?;
    state.finish_key_journal(start.request_id, db::JournalKind::MasterAccountMove, "done", &[])?;
    let at = now(state)?;
    let mut sync = state.db.sync_state()?;
    sync.remote_revision = state.session.as_ref().map(|session| session.state.revision());
    sync.last_poll = Some(at);
    if let Some(session) = &state.session {
        record_envelope_revision(&mut sync, session.envelope_revision);
    }
    state.db.set_sync_state(&sync)?;
    Ok(result)
}

pub(crate) async fn remove_master(
    state: &Arc<Mutex<CoreState>>,
    request_id: RequestId,
    account_id: AccountId,
    cancel: CancelFlag,
) -> Result<CommandResult, AppError> {
    let start = {
        let mut guard = state.lock().await;
        prepare_move(&mut guard, request_id, account_id).await?
    };
    if let Err(error) = copy_all(&start).await {
        let mut guard = state.lock().await;
        abandon_move(&mut guard, request_id);
        return Err(error);
    }
    let committed = {
        let mut guard = state.lock().await;
        if cancel.is_cancelled() {
            Err(AppError::OperationCancelled)
        } else {
            commit_roles(&mut guard, &start).await
        }
    };
    if let Err(error) = committed {
        let mut guard = state.lock().await;
        abandon_move(&mut guard, request_id);
        return Err(error);
    }
    let parts_left = {
        let guard = state.lock().await;
        guard.db.projection()?.parts.iter().any(|part| part.account_id == account_id)
    };
    if parts_left {
        let mut guard = state.lock().await;
        abandon_move(&mut guard, request_id);
        return Err(AppError::MasterMoveUnavailable);
    }
    if let Err(error) = mirror_and_delete(&start, &cancel).await {
        let mut guard = state.lock().await;
        abandon_move(&mut guard, request_id);
        return Err(error);
    }
    let mut guard = state.lock().await;
    finish_move(&mut guard, start).await
}

fn abandon_move(state: &mut CoreState, request_id: RequestId) {
    state.master_move_in_progress = false;
    let entry = match state.db.journal_entry(request_id) {
        Ok(Some(entry)) => entry,
        Ok(None) => return,
        Err(error) => {
            tracing::warn!(code = error.code(), "could not read the master move journal");
            return;
        }
    };
    if entry.state != db::JournalState::Pending {
        return;
    }
    if let Err(error) = state.db.release_transaction(request_id) {
        tracing::warn!(code = error.code(), "could not release the master move transaction");
    }
    if let Err(error) = state.db.mark_journal_failed(request_id, entry.updated_at) {
        tracing::warn!(code = error.code(), "could not mark the master move journal failed");
    }
}

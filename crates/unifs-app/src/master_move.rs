use unifs_protocol::CommandResult;
use unifs_provider_api::{CancelFlag, ObjectInfo, ObjectName};
use unifs_types::{AccountId, AccountRecordPatch, AccountRole, VaultOp};

use crate::commit::{commit_ops, load_store, now};
use crate::error::AppError;
use crate::objects::VaultStore;
use crate::state::CoreState;

fn object_name(name: &[u8]) -> Result<ObjectName, AppError> {
    ObjectName::from_bytes(name).map_err(AppError::Provider)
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
    if existing.iter().any(|candidate| candidate.size == object.size) {
        return Ok(());
    }
    let bytes = source.download(object).await?;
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
    let expected = unifs_storage::md5_hash(&bytes);
    if let Some(checksum) = &uploaded.checksum {
        if checksum != &expected {
            return Err(AppError::VaultCorrupt);
        }
    }
    Ok(())
}

async fn mirror_all(source: &VaultStore, target: &VaultStore) -> Result<(), AppError> {
    for object in source.list_vault().await? {
        copy_object(source, target, &object, false).await?;
    }
    for object in source.list_recovery().await? {
        copy_object(source, target, &object, true).await?;
    }
    Ok(())
}

async fn delete_all(store: &VaultStore) -> Result<(), AppError> {
    for object in store.list_vault().await? {
        store.delete(&object).await?;
    }
    for object in store.list_recovery().await? {
        store.delete(&object).await?;
    }
    Ok(())
}

pub(crate) async fn remove_master(
    state: &mut CoreState,
    request_id: unifs_types::RequestId,
    account_id: AccountId,
    cancel: CancelFlag,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    if state
        .db
        .journal_entries(Some(unifs_db::JournalKind::MasterAccountMove))?
        .iter()
        .any(|entry| entry.state == unifs_db::JournalState::Pending)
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
        .filter(|(_, runtime)| runtime.record.status == unifs_types::AccountStatus::Active)
        .map(|(id, _)| *id)
        .min()
        .ok_or(AppError::MasterMoveUnavailable)?;
    let source_store = load_store(state).await?;
    let target_provider = state.provider(target)?;
    let target_vault =
        state.ensure_location(target, unifs_provider_api::LocationKind::Vault).await?;
    let target_recovery =
        state.ensure_location(target, unifs_provider_api::LocationKind::Recovery).await?;
    let target_store = VaultStore {
        provider: target_provider,
        vault_location: target_vault,
        recovery_location: target_recovery,
        max_object_bytes: crate::commit::object_limit(state),
    };
    state.persist_key_journal(
        request_id,
        unifs_db::JournalKind::MasterAccountMove,
        &format!("started:{target}"),
        &[],
    )?;
    mirror_all(&source_store, &target_store).await?;
    if cancel.is_cancelled() {
        return Err(AppError::OperationCancelled);
    }
    state.persist_key_journal(
        request_id,
        unifs_db::JournalKind::MasterAccountMove,
        "copied",
        &[],
    )?;
    commit_ops(
        state,
        vec![
            VaultOp::AccountUpdated {
                account_id,
                patch: AccountRecordPatch {
                    role: Some(AccountRole::Secondary),
                    ..AccountRecordPatch::default()
                },
            },
            VaultOp::AccountUpdated {
                account_id: target,
                patch: AccountRecordPatch {
                    role: Some(AccountRole::Master),
                    ..AccountRecordPatch::default()
                },
            },
        ],
    )
    .await?;
    crate::commit::after_commit(state).await;
    if let Some(runtime) = state.accounts.get_mut(&account_id) {
        runtime.record.role = AccountRole::Secondary;
    }
    if let Some(runtime) = state.accounts.get_mut(&target) {
        runtime.record.role = AccountRole::Master;
    }
    state.persist_key_journal(
        request_id,
        unifs_db::JournalKind::MasterAccountMove,
        "roles_committed",
        &[],
    )?;
    mirror_all(&source_store, &target_store).await?;
    delete_all(&source_store).await?;
    let result = crate::accounts::finish_removal(state, account_id).await?;
    state.finish_key_journal(request_id, unifs_db::JournalKind::MasterAccountMove, "done", &[])?;
    let at = now(state)?;
    state.db.set_sync_state(&unifs_db::SyncState {
        remote_revision: state.session.as_ref().map(|session| session.state.revision()),
        last_poll: Some(at),
        envelope_revision: state.session.as_ref().map(|session| session.envelope_revision),
    })?;
    Ok(result)
}

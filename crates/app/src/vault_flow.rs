use crate::error::AppError;
use crate::objects::VaultStore;
use crate::state::CoreState;
use crate::vault_common::emit_recovery;
#[cfg(test)]
use crate::vault_create::ensure_empty_vault_location;
use crate::vault_create::{prepare_create_context, prepare_fresh_vault, publish_created};
use crate::vault_rebind::RebindSession;
#[cfg(test)]
use crate::vault_rebind::{restore_skipped_secondary, restore_target_credentials};
use crate::vault_rebuild::{begin_rebuild, discover_envelope, prepare_rebuild, publish_rebuilt};
use crate::vault_recovery::prepare_recovery_unlock;
#[cfg(test)]
use credstore::CredentialSlot;
use crypto::EnvelopeKeys;
use protocol::{CommandResult, RecoveryKeySet, UnlockMethod};
#[cfg(test)]
use types::VaultId;
use types::{EncryptionMode, EnvelopeRevision};

pub(crate) async fn create(
    state: &mut CoreState,
    password: &[u8],
    encryption_default: EncryptionMode,
) -> Result<CommandResult, AppError> {
    let context = prepare_create_context(state)?;
    let vault_id = context.vault_id;
    let mut rebinds = RebindSession::begin(state, vault_id, context.master)?;
    rebinds.commit(state)?;
    rebinds.update_pending_providers(state);
    rebinds.snapshot_finalizations();
    rebinds.capture_key_state(state);
    state.vault_id = Some(vault_id);
    let outcome = prepare_fresh_vault(
        state,
        password,
        encryption_default,
        vault_id,
        context.master,
        &context.ordered_pending,
        &context.roles,
        &mut rebinds,
    )
    .await;
    let prepared_create = match outcome {
        Ok(outcome) => outcome,
        Err(error) => {
            rebinds.rollback(state, vault_id);
            return Err(error);
        }
    };
    publish_created(state, vault_id, encryption_default, prepared_create, &mut rebinds).await
}

pub(crate) async fn rebuild_from_cloud(
    state: &mut CoreState,
    store: &VaultStore,
    keys: EnvelopeKeys,
    envelope_revision: EnvelopeRevision,
    method: UnlockMethod,
    recovery_keys: Option<RecoveryKeySet>,
) -> Result<CommandResult, AppError> {
    let (vault_id, snapshot, snapshot_accounts, mut rebinds) =
        begin_rebuild(state, store, &keys).await?;
    let rebuilt = prepare_rebuild(
        state,
        store,
        &keys,
        envelope_revision,
        vault_id,
        &snapshot,
        &snapshot_accounts,
        &mut rebinds,
    )
    .await;
    let prepared_rebuild = match rebuilt {
        Ok(rebuilt) => rebuilt,
        Err(error) => {
            rebinds.rollback(state, vault_id);
            return Err(error);
        }
    };
    publish_rebuilt(
        state,
        vault_id,
        envelope_revision,
        method,
        recovery_keys,
        prepared_rebuild,
        &mut rebinds,
    )
    .await
}

pub(crate) async fn unlock(
    state: &mut CoreState,
    password: &[u8],
) -> Result<CommandResult, AppError> {
    let (_, store, keys, revision) = discover_envelope(state, password).await?;
    rebuild_from_cloud(state, &store, keys, revision, UnlockMethod::Password, None).await
}

pub(crate) async fn unlock_with_recovery(
    state: &mut CoreState,
    request_id: types::RequestId,
    recovery_text: &str,
    new_password: &[u8],
) -> Result<CommandResult, AppError> {
    let (store, keys, revision, set) =
        prepare_recovery_unlock(state, request_id, recovery_text, new_password).await?;
    let result =
        rebuild_from_cloud(state, &store, keys, revision, UnlockMethod::RecoveryKey, Some(set))
            .await?;
    store.delete_envelopes_except(revision).await?;
    state.set_recovery_present(5);
    emit_recovery(state, 5);
    Ok(result)
}

pub(crate) async fn change_password(
    state: &mut CoreState,
    request_id: types::RequestId,
    current: &[u8],
    new: &[u8],
) -> Result<CommandResult, AppError> {
    crate::vault_recovery::change_password(state, request_id, current, new).await
}

pub(crate) async fn regenerate_recovery(
    state: &mut CoreState,
    request_id: types::RequestId,
    password: &[u8],
) -> Result<CommandResult, AppError> {
    crate::vault_recovery::regenerate_recovery(state, request_id, password).await
}

pub(crate) async fn acknowledge_recovery_keys(
    state: &mut crate::state::CoreState,
    _request_id: types::RequestId,
) -> Result<protocol::CommandResult, AppError> {
    state.session_state()?;
    let vault_id = state.context_vault_id().ok_or(AppError::VaultLocked)?;
    state.db.set_recovery_acknowledged(vault_id, true)?;
    Ok(protocol::CommandResult::RecoveryKeysAcknowledged)
}

pub(crate) async fn confirm_recovery_keys(
    state: &mut CoreState,
    request_id: types::RequestId,
) -> Result<CommandResult, AppError> {
    crate::vault_recovery::confirm_recovery_keys(state, request_id).await
}

pub(crate) async fn rotate(
    state: &mut CoreState,
    request_id: types::RequestId,
    password: &[u8],
) -> Result<CommandResult, AppError> {
    crate::vault_rotation::rotate_inner(state, request_id, password, None, &[]).await
}

pub(crate) async fn rotate_resume(
    state: &mut CoreState,
    request_id: types::RequestId,
    password: &[u8],
) -> Result<CommandResult, AppError> {
    let (_, persisted, lookups) = state
        .pending_key_journal(db::JournalKind::VaultKeyRotation)?
        .ok_or(AppError::OperationNotFound)?;
    if state.session.is_none() {
        unlock(state, password).await?;
    }
    crate::vault_rotation::rotate_inner(
        state,
        request_id,
        password,
        Some(persisted.as_str()),
        &lookups,
    )
    .await
}

#[cfg(test)]
mod tests;

use crate::commit::decode_limits;
use crate::error::AppError;
use crate::objects::VaultStore;
use crate::state::CoreState;
use crate::vault_common::emit_recovery;
use crate::vault_create::{prepare_create_context, prepare_fresh_vault, publish_created};
use crate::vault_rebind::RebindSession;
use crate::vault_rebuild::{
    begin_rebuild, discover_envelope, download_rebuild, prepare_envelope_search, prepare_rebuild,
    publish_rebuilt, DiscoveredEnvelope, EnvelopeSearch, RebuildDownload,
};
use crate::vault_recovery::prepare_recovery_unlock;
use crypto::EnvelopeKeys;
use protocol::{CommandResult, RecoveryKeySet, UnlockMethod};
use types::{AccountId, AccountRecord, EncryptionMode, EnvelopeRevision, SnapshotPayload, VaultId};

pub(crate) async fn create(
    state: &mut CoreState,
    password: &[u8],
    encryption_default: EncryptionMode,
) -> Result<CommandResult, AppError> {
    let context = prepare_create_context(state)?;
    let vault_id = context.vault_id;
    let mut rebinds =
        RebindSession::begin(state, vault_id, context.master, None).inspect_err(|error| {
            tracing::warn!(code = error.code(), "create_vault.rebind_begin_failed");
        })?;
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

pub(crate) struct UnlockStart {
    envelope_revision: EnvelopeRevision,
    vault_id: VaultId,
    snapshot: SnapshotPayload,
    snapshot_accounts: std::collections::BTreeMap<AccountId, AccountRecord>,
    store: VaultStore,
    keys: EnvelopeKeys,
    limits: vault::DecodeLimits,
    rebinds: RebindSession,
}

pub(crate) async fn unlock_prepare(state: &mut CoreState) -> Result<EnvelopeSearch, AppError> {
    prepare_envelope_search(state).await
}

pub(crate) async fn unlock_discover(
    search: EnvelopeSearch,
    password: &[u8],
) -> Result<DiscoveredEnvelope, AppError> {
    discover_envelope(search, password).await
}

pub(crate) async fn unlock_start(
    state: &mut CoreState,
    discovered: DiscoveredEnvelope,
) -> Result<UnlockStart, AppError> {
    if let Some(session) = state.session.as_ref() {
        if session.envelope_revision > discovered.revision {
            return Err(AppError::EnvelopeConflict);
        }
    }
    let limits = decode_limits(state);
    let (vault_id, snapshot, snapshot_accounts, rebinds) =
        begin_rebuild(state, &discovered.store, &discovered.keys).await?;
    state.rebuild_in_progress = true;
    Ok(UnlockStart {
        envelope_revision: discovered.revision,
        vault_id,
        snapshot,
        snapshot_accounts,
        store: discovered.store,
        keys: discovered.keys,
        limits,
        rebinds,
    })
}

pub(crate) async fn unlock_download(start: &UnlockStart) -> Result<RebuildDownload, AppError> {
    download_rebuild(&start.store, &start.keys, start.vault_id, &start.snapshot, &start.limits)
        .await
}

pub(crate) async fn unlock_finish(
    state: &mut CoreState,
    start: UnlockStart,
    download: Result<RebuildDownload, AppError>,
) -> Result<CommandResult, AppError> {
    finish_rebuild(state, start, download, UnlockMethod::Password, None).await
}

async fn finish_rebuild(
    state: &mut CoreState,
    start: UnlockStart,
    download: Result<RebuildDownload, AppError>,
    method: UnlockMethod,
    recovery_keys: Option<RecoveryKeySet>,
) -> Result<CommandResult, AppError> {
    state.rebuild_in_progress = false;
    let UnlockStart {
        envelope_revision,
        vault_id,
        snapshot,
        snapshot_accounts,
        store,
        keys,
        mut rebinds,
        ..
    } = start;
    let download = match download {
        Ok(download) => download,
        Err(error) => {
            rebinds.rollback(state, vault_id);
            return Err(error);
        }
    };
    let rebuilt = prepare_rebuild(
        state,
        &store,
        &keys,
        envelope_revision,
        &snapshot,
        &snapshot_accounts,
        &mut rebinds,
        download,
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
    let search = unlock_prepare(state).await?;
    let discovered = unlock_discover(search, password).await?;
    let start = unlock_start(state, discovered).await?;
    let download = unlock_download(&start).await;
    unlock_finish(state, start, download).await
}

pub(crate) struct RecoveryUnlockStart {
    start: UnlockStart,
    set: RecoveryKeySet,
}

pub(crate) async fn unlock_with_recovery_prepare(
    state: &mut CoreState,
    recovery_text: &str,
) -> Result<crate::vault_recovery::RecoverySearch, AppError> {
    prepare_recovery_unlock(state, recovery_text).await
}

pub(crate) async fn unlock_with_recovery_publish(
    search: crate::vault_recovery::RecoverySearch,
    new_password: &[u8],
) -> Result<crate::vault_recovery::RecoveryPublished, AppError> {
    crate::vault_recovery::publish_recovery_unlock(search, new_password).await
}

pub(crate) async fn unlock_with_recovery_start(
    state: &mut CoreState,
    request_id: types::RequestId,
    published: crate::vault_recovery::RecoveryPublished,
) -> Result<RecoveryUnlockStart, AppError> {
    let (store, keys, envelope_revision, set) =
        crate::vault_recovery::start_recovery_unlock(state, request_id, published).await?;
    let limits = decode_limits(state);
    let (vault_id, snapshot, snapshot_accounts, rebinds) =
        begin_rebuild(state, &store, &keys).await?;
    state.rebuild_in_progress = true;
    Ok(RecoveryUnlockStart {
        start: UnlockStart {
            envelope_revision,
            vault_id,
            snapshot,
            snapshot_accounts,
            store,
            keys,
            limits,
            rebinds,
        },
        set,
    })
}

pub(crate) async fn unlock_with_recovery_download(
    start: &RecoveryUnlockStart,
) -> Result<RebuildDownload, AppError> {
    unlock_download(&start.start).await
}

pub(crate) async fn unlock_with_recovery_finish(
    state: &mut CoreState,
    start: RecoveryUnlockStart,
    download: Result<RebuildDownload, AppError>,
) -> Result<CommandResult, AppError> {
    let RecoveryUnlockStart { start, set } = start;
    let store = start.store.clone();
    let envelope_revision = start.envelope_revision;
    let result =
        finish_rebuild(state, start, download, UnlockMethod::RecoveryKey, Some(set)).await?;
    store.delete_envelopes_except(envelope_revision).await?;
    state.set_recovery_present(5);
    emit_recovery(state, 5);
    Ok(result)
}

pub(crate) async fn change_password_start(
    state: &mut CoreState,
    request_id: types::RequestId,
    current: &[u8],
    new: &[u8],
) -> Result<crate::vault_recovery::PasswordChangeStart, AppError> {
    crate::vault_recovery::change_password_start(state, request_id, current, new).await
}

pub(crate) async fn change_password(
    state: &mut CoreState,
    request_id: types::RequestId,
    current: &[u8],
    new: &[u8],
) -> Result<CommandResult, AppError> {
    let start = change_password_start(state, request_id, current, new).await?;
    let published = change_password_publish(&start).await?;
    change_password_finish(state, start, published).await
}

pub(crate) async fn change_password_publish(
    start: &crate::vault_recovery::PasswordChangeStart,
) -> Result<crate::vault_recovery::PasswordChangePublished, AppError> {
    crate::vault_recovery::change_password_publish(start).await
}

pub(crate) async fn change_password_finish(
    state: &mut CoreState,
    start: crate::vault_recovery::PasswordChangeStart,
    published: crate::vault_recovery::PasswordChangePublished,
) -> Result<CommandResult, AppError> {
    crate::vault_recovery::change_password_finish(state, start, published).await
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

pub(crate) async fn rotate_search(
    state: &mut CoreState,
) -> Result<crate::vault_rotation::RotationSearch, AppError> {
    crate::vault_rotation::rotation_search(state).await
}

pub(crate) async fn rotate_discover(
    search: crate::vault_rotation::RotationSearch,
    password: &[u8],
) -> Result<crate::vault_rotation::RotationDiscovered, AppError> {
    crate::vault_rotation::rotation_discover(search, password).await
}

pub(crate) async fn rotate_prepare(
    state: &mut CoreState,
    request_id: types::RequestId,
    discovered: crate::vault_rotation::RotationDiscovered,
    resume_state: Option<&str>,
    resume_lookups: &[String],
) -> Result<crate::vault_rotation::RotationStart, AppError> {
    crate::vault_rotation::rotation_prepare(
        state,
        request_id,
        discovered,
        resume_state,
        resume_lookups,
    )
    .await
}

pub(crate) async fn rotate_run(
    start: &crate::vault_rotation::RotationStart,
    password: &[u8],
) -> Result<crate::vault_rotation::RotationRun, AppError> {
    crate::vault_rotation::rotation_run(start, password).await
}

pub(crate) async fn rotate_finish(
    state: &mut CoreState,
    start: crate::vault_rotation::RotationStart,
    run: crate::vault_rotation::RotationRun,
) -> Result<CommandResult, AppError> {
    crate::vault_rotation::rotation_finish(state, start, run).await
}

pub(crate) fn rotate_abort(state: &mut CoreState) {
    crate::vault_rotation::rotation_abort(state);
}

pub(crate) struct RotationResume {
    pub(crate) request_id: types::RequestId,
    pub(crate) persisted: String,
    pub(crate) lookups: Vec<String>,
}

pub(crate) fn rotation_resume(
    state: &mut CoreState,
    request_id: types::RequestId,
) -> Result<Option<RotationResume>, AppError> {
    if let Some((journal_id, persisted, lookups)) =
        state.pending_key_journal(db::JournalKind::VaultKeyRotation)?
    {
        return Ok(Some(RotationResume { request_id: journal_id, persisted, lookups }));
    }
    let started_by_self = state.session.as_ref().is_some_and(|session| {
        session.state.open_rotation() == Some(types::RotationScope::VaultKey)
            && session.state.pending_ops().values().any(|pending| {
                pending.kind == types::PendingVaultOpKind::VaultKeyRotation
                    && pending.started_by_device == state.device_id
            })
    });
    if !started_by_self {
        return Ok(None);
    }
    state.persist_key_journal(request_id, db::JournalKind::VaultKeyRotation, "started", &[])?;
    Ok(Some(RotationResume { request_id, persisted: "started".to_owned(), lookups: Vec::new() }))
}

pub(crate) fn rotation_resume_needs_unlock(state: &CoreState, resume: &RotationResume) -> bool {
    state.session.is_none()
        || crate::vault_rotation::rotation_step(Some(resume.persisted.as_str())) > 3
}

pub(crate) async fn rotate_resume(
    state: &mut CoreState,
    resume: RotationResume,
    password: &[u8],
) -> Result<CommandResult, AppError> {
    if rotation_resume_needs_unlock(state, &resume) {
        unlock(state, password).await?;
    }
    crate::vault_rotation::rotate_inner(
        state,
        resume.request_id,
        password,
        Some(resume.persisted.as_str()),
        &resume.lookups,
    )
    .await
}

#[cfg(test)]
mod tests;

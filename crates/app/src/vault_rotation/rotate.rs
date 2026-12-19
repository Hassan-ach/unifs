use std::sync::Arc;

use crypto::{
    derive_recovery_lookup, open_envelope, seal_envelope, seal_recovery_copy, EnvelopeKeys,
    KeyPurpose, RecoveryKey, SecretKey, VersionedKey,
};
use protocol::{CommandResult, RecoveryKeySet, SecretString};
use support::Clock;
use types::{
    EnvelopeRevision, KeyVersion, PendingVaultOpKind, PendingVaultOpSummary, RequestId,
    RotationScope, VaultId, VaultOp,
};
use vault::{ChangeRecordName, EnvelopeObjectName};

use crate::commit::{load_store, now, update_sync_state};
use crate::error::AppError;
use crate::ids::new_uuid;
use crate::objects::VaultStore;
use crate::ports::AppRng;
use crate::state::{CoreState, KeyJournal};
use crate::vault_common::{argon2_limits, argon2_policy, emit_recovery, emit_sync};
use crate::vault_recovery::{prune_stale_recovery, PrunePolicy};

use super::snapshot::{converge_rotation_snapshot, RotationWorking};

pub(crate) fn rotation_step(state: Option<&str>) -> u8 {
    match state {
        Some("started") => 1,
        Some("dual_key_envelope_uploaded") => 2,
        Some("new_snapshot_written") => 3,
        Some("old_key_objects_removed") => 4,
        Some("single_key_envelope_uploaded") => 5,
        Some("rotation_finished") => 6,
        Some("recovery_set_replaced") => 7,
        _ => 0,
    }
}

fn duplicate_keys(keys: &EnvelopeKeys) -> Result<EnvelopeKeys, AppError> {
    let vault_keys = keys
        .vault_keys()
        .iter()
        .map(|entry| VersionedKey::new(entry.version(), entry.key().duplicate()))
        .collect();
    let file_keys = keys
        .file_keys()
        .iter()
        .map(|entry| VersionedKey::new(entry.version(), entry.key().duplicate()))
        .collect();
    Ok(EnvelopeKeys::new(vault_keys, file_keys)?)
}

pub(crate) struct RotationSearch {
    store: VaultStore,
    limits: crypto::Argon2Limits,
}

pub(crate) struct RotationDiscovered {
    store: VaultStore,
    keys: EnvelopeKeys,
    envelope_revision: EnvelopeRevision,
}

pub(crate) struct RotationStart {
    step: u8,
    request_id: RequestId,
    store: VaultStore,
    keys: EnvelopeKeys,
    envelope_revision: EnvelopeRevision,
    session: vault::VaultState,
    vault_id: VaultId,
    current_version: KeyVersion,
    rotation_op_id: Option<uuid::Uuid>,
    journal: KeyJournal,
    rng: AppRng,
    policy: crypto::Argon2Policy,
    limits: crypto::Argon2Limits,
    encode: vault::EncodeOptions,
    decode: vault::DecodeLimits,
    decode_limit: usize,
    clock: Arc<dyn Clock>,
    resume_lookups: Vec<String>,
}

pub(crate) struct RotationRun {
    dual: EnvelopeKeys,
    single: EnvelopeKeys,
    session: vault::VaultState,
    records: Vec<(types::ChangeRecordHeader, ChangeRecordName)>,
    key_version: KeyVersion,
    single_revision: EnvelopeRevision,
    single_object_id: Option<Vec<u8>>,
    recovery_set: RecoveryKeySet,
    lookup_texts: Vec<String>,
}

pub(crate) async fn rotation_search(state: &mut CoreState) -> Result<RotationSearch, AppError> {
    let store = load_store(state).await?;
    Ok(RotationSearch { store, limits: argon2_limits(state) })
}

pub(crate) async fn rotation_discover(
    search: RotationSearch,
    password: &[u8],
) -> Result<RotationDiscovered, AppError> {
    let envelopes = search.store.envelopes().await?;
    let selected = sync::select_envelope(&envelopes).ok_or(AppError::VaultNotFound)?;
    let bytes = search.store.download(&selected.object).await?;
    let opened = match open_envelope(password, &bytes, &search.limits) {
        Ok(opened) => opened,
        Err(crypto::Error::Aead) => return Err(AppError::InvalidPassword),
        Err(error) => return Err(AppError::Crypto(error)),
    };
    let envelope_revision = opened.revision();
    Ok(RotationDiscovered { store: search.store, keys: opened.into_keys(), envelope_revision })
}

pub(crate) async fn rotation_prepare(
    state: &mut CoreState,
    request_id: RequestId,
    discovered: RotationDiscovered,
    resume_state: Option<&str>,
    resume_lookups: &[String],
) -> Result<RotationStart, AppError> {
    if state.rotation_in_progress {
        return Err(AppError::OperationInProgress);
    }
    let vault_id = state.session_state()?.vault_id();
    let step = rotation_step(resume_state);
    let current_version = discovered
        .keys
        .vault_keys()
        .iter()
        .max_by_key(|entry| entry.version().0)
        .map(|entry| entry.version())
        .unwrap_or(KeyVersion(1));
    let device_id = state.device_id;

    let rotation_op_id = if step == 0 {
        sync::rotation_guard(state.session_state()?, device_id, false)?;
        let summary = PendingVaultOpSummary {
            op_id: new_uuid(&mut state.rng)?,
            kind: PendingVaultOpKind::VaultKeyRotation,
            started_by_device: device_id,
            started_at: now(state)?,
            subject_account_id: None,
            note: None,
        };
        state.persist_key_journal(request_id, db::JournalKind::VaultKeyRotation, "started", &[])?;
        crate::commit::commit_ops(
            state,
            vec![
                VaultOp::PendingOpSet { summary: summary.clone() },
                VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id },
            ],
        )
        .await?;
        crate::commit::after_commit(state).await;
        Some(summary.op_id)
    } else if step <= 5 {
        let existing = state
            .session_state()?
            .pending_ops()
            .values()
            .find(|pending| {
                pending.kind == PendingVaultOpKind::VaultKeyRotation
                    && pending.started_by_device == device_id
            })
            .map(|pending| pending.op_id);
        match existing {
            Some(op_id) => Some(op_id),
            None if step == 1 => {
                let summary = PendingVaultOpSummary {
                    op_id: new_uuid(&mut state.rng)?,
                    kind: PendingVaultOpKind::VaultKeyRotation,
                    started_by_device: device_id,
                    started_at: now(state)?,
                    subject_account_id: None,
                    note: None,
                };
                crate::commit::commit_ops(
                    state,
                    vec![
                        VaultOp::PendingOpSet { summary: summary.clone() },
                        VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id },
                    ],
                )
                .await?;
                crate::commit::after_commit(state).await;
                state.persist_key_journal(
                    request_id,
                    db::JournalKind::VaultKeyRotation,
                    "started",
                    &[],
                )?;
                Some(summary.op_id)
            }
            None => return Err(AppError::SyncPaused),
        }
    } else {
        None
    };

    let session = state.session.as_ref().ok_or(AppError::VaultLocked)?.state.clone();
    let journal = state.key_journal();
    let rng = state.rng.clone();
    let policy = argon2_policy(state);
    let limits = argon2_limits(state);
    let encode = crate::commit::encode_options(state);
    let decode = crate::commit::decode_limits(state);
    let decode_limit =
        usize::try_from(state.config.vault_decode_limit_bytes()).unwrap_or(usize::MAX);
    let clock = Arc::clone(&state.clock);
    let resume_lookups = resume_lookups.to_vec();
    state.rotation_in_progress = true;
    Ok(RotationStart {
        step,
        request_id,
        store: discovered.store,
        keys: discovered.keys,
        envelope_revision: discovered.envelope_revision,
        session,
        vault_id,
        current_version,
        rotation_op_id,
        journal,
        rng,
        policy,
        limits,
        encode,
        decode,
        decode_limit,
        clock,
        resume_lookups,
    })
}

pub(crate) async fn rotation_run(
    start: &RotationStart,
    password: &[u8],
) -> Result<RotationRun, AppError> {
    let mut rng = start.rng.clone();
    let (new_version, new_key) = if start.step <= 1 {
        let version =
            KeyVersion(start.current_version.0.checked_add(1).ok_or(AppError::InvalidErrorCode)?);
        (version, SecretKey::generate(&mut rng)?)
    } else {
        (
            start.current_version,
            start.keys.key_for_version(KeyPurpose::Vault, start.current_version)?.duplicate(),
        )
    };

    let (dual, dual_revision) = if start.step <= 1 {
        let current_key =
            start.keys.key_for_version(KeyPurpose::Vault, start.current_version)?.duplicate();
        let dual = EnvelopeKeys::new(
            vec![
                VersionedKey::new(start.current_version, current_key),
                VersionedKey::new(new_version, new_key.duplicate()),
            ],
            start
                .keys
                .file_keys()
                .iter()
                .map(|entry| VersionedKey::new(entry.version(), entry.key().duplicate()))
                .collect(),
        )?;
        let revision = EnvelopeRevision(start.envelope_revision.0.saturating_add(1));
        let envelope =
            seal_envelope(password, revision, &dual, &start.policy, &start.limits, &mut rng)?;
        start
            .store
            .publish_envelope(&EnvelopeObjectName::new(revision).to_string(), &envelope)
            .await?;
        start.journal.persist(
            start.request_id,
            db::JournalKind::VaultKeyRotation,
            "dual_key_envelope_uploaded",
            &[],
            &[],
        )?;
        (dual, revision)
    } else {
        (duplicate_keys(&start.keys)?, start.envelope_revision)
    };

    let mut working = RotationWorking {
        session: start.session.clone(),
        clock: Arc::clone(&start.clock),
        rng: rng.clone(),
        encode: start.encode,
        decode: start.decode,
        decode_limit: start.decode_limit,
        vault_id: start.vault_id,
        records: Vec::new(),
    };

    if start.step <= 3 {
        let (revision, uploaded_snapshot) =
            converge_rotation_snapshot(&mut working, &start.store, &dual, new_version, &new_key)
                .await?;
        start.journal.persist(
            start.request_id,
            db::JournalKind::VaultKeyRotation,
            "new_snapshot_written",
            &[],
            &[],
        )?;
        for (name, object) in start.store.snapshots().await? {
            if name.revision() <= revision
                && object.provider_object_id != uploaded_snapshot.provider_object_id
            {
                start.store.delete(&object).await?;
            }
        }
        for candidate in start.store.change_records().await? {
            if candidate.name.revision() <= revision {
                start.store.delete(&candidate.object).await?;
            }
        }
        start.journal.persist(
            start.request_id,
            db::JournalKind::VaultKeyRotation,
            "old_key_objects_removed",
            &[],
            &[],
        )?;
    }

    let single = EnvelopeKeys::new(
        vec![VersionedKey::new(new_version, new_key.duplicate())],
        start
            .keys
            .file_keys()
            .iter()
            .map(|entry| VersionedKey::new(entry.version(), entry.key().duplicate()))
            .collect(),
    )?;
    let single_revision = if start.step <= 4 {
        EnvelopeRevision(dual_revision.0.saturating_add(1))
    } else {
        start.envelope_revision
    };
    let mut single_object_id = None;
    if start.step <= 4 {
        let single_envelope = seal_envelope(
            password,
            single_revision,
            &single,
            &start.policy,
            &start.limits,
            &mut rng,
        )?;
        let uploaded = start
            .store
            .publish_envelope(
                &EnvelopeObjectName::new(single_revision).to_string(),
                &single_envelope,
            )
            .await?;
        single_object_id = Some(uploaded);
        start.journal.persist(
            start.request_id,
            db::JournalKind::VaultKeyRotation,
            "single_key_envelope_uploaded",
            &[],
            &[],
        )?;
    }

    if start.step > 6 {
        for lookup in &start.resume_lookups {
            if let Some(object) = start.store.find_recovery(lookup).await? {
                start.store.delete(&object).await?;
            }
        }
    }
    let recovery_keys = [
        RecoveryKey::generate(&mut rng)?,
        RecoveryKey::generate(&mut rng)?,
        RecoveryKey::generate(&mut rng)?,
        RecoveryKey::generate(&mut rng)?,
        RecoveryKey::generate(&mut rng)?,
    ];
    let lookups = recovery_keys
        .each_ref()
        .map(derive_recovery_lookup)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    for (recovery, lookup) in recovery_keys.iter().zip(&lookups) {
        let copy = seal_recovery_copy(&single, recovery, &mut rng)?;
        start.store.upload_recovery_object(&lookup.to_lower_hex(), &copy).await?;
    }
    let lookup_texts: Vec<String> = lookups.iter().map(|lookup| lookup.to_lower_hex()).collect();
    let recovery_secrets = recovery_keys.each_ref().map(|key| SecretString::new(key.encode()));
    Ok(RotationRun {
        dual,
        single,
        session: working.session,
        records: working.records,
        key_version: new_version,
        single_revision,
        single_object_id,
        recovery_set: RecoveryKeySet::new(recovery_secrets),
        lookup_texts,
    })
}

pub(crate) async fn rotation_finish(
    state: &mut CoreState,
    start: RotationStart,
    run: RotationRun,
) -> Result<CommandResult, AppError> {
    state.rotation_in_progress = false;
    let conflict = {
        let session = state.session.as_ref().ok_or(AppError::VaultLocked)?;
        session.envelope_revision > start.envelope_revision
            || session.state.revision() != start.session.revision()
    };
    if conflict {
        if let Some(object_id) = &run.single_object_id {
            start.store.discard_uploaded(object_id).await;
        }
        rollback_rotation(state, &start).await;
        return Err(AppError::EnvelopeConflict);
    }
    start.store.delete_envelopes_except(run.single_revision).await?;
    for (record, name) in &run.records {
        crate::commit::apply_record(state, record)?;
        state.applied.record(record.revision, *name)?;
        crate::commit::update_sync_state(state, record.revision)?;
    }
    state.session.as_mut().ok_or(AppError::VaultLocked)?.state = run.session;
    state.save_keys(&run.dual)?;
    if start.step <= 5 {
        crate::commit::commit_ops(
            state,
            vec![
                VaultOp::PendingOpCleared {
                    op_id: start.rotation_op_id.ok_or(AppError::SyncPaused)?,
                },
                VaultOp::RotationFinished { scope: RotationScope::VaultKey },
            ],
        )
        .await?;
        crate::commit::after_commit(state).await;
        state.persist_key_journal(
            start.request_id,
            db::JournalKind::VaultKeyRotation,
            "rotation_finished",
            &[],
        )?;
    }
    state.db.set_recovery_lookups(&run.lookup_texts)?;
    let backup = crate::backup::store(state).await;
    let mut stores = vec![(&start.store, PrunePolicy::Required)];
    if let Some(backup) = &backup {
        stores.push((backup, PrunePolicy::BestEffort));
    }
    prune_stale_recovery(&run.lookup_texts, &stores).await?;
    state.persist_key_journal(
        start.request_id,
        db::JournalKind::VaultKeyRotation,
        "recovery_set_replaced",
        &run.lookup_texts,
    )?;
    state.finish_key_journal(
        start.request_id,
        db::JournalKind::VaultKeyRotation,
        "done",
        &run.lookup_texts,
    )?;
    state.save_keys(&run.single)?;
    if let Some(session) = state.session.as_mut() {
        session.envelope_revision = run.single_revision;
    }
    state.db.set_recovery_acknowledged(start.vault_id, false)?;
    state.backup_due = true;
    state.set_recovery_present(5);
    emit_recovery(state, 5);
    let revision = state.session_state()?.revision();
    update_sync_state(state, revision)?;
    emit_sync(state, Some(revision));
    Ok(CommandResult::VaultKeyRotated {
        key_version: run.key_version,
        envelope_revision: run.single_revision,
        recovery_keys: Some(run.recovery_set),
    })
}

async fn rollback_rotation(state: &mut CoreState, start: &RotationStart) {
    if let Some(op_id) = start.rotation_op_id {
        let ready = state.session_state().is_ok_and(|session| {
            session.pending_ops().contains_key(&op_id)
                && session.open_rotation() == Some(RotationScope::VaultKey)
        });
        if ready {
            if let Err(error) = crate::commit::commit_ops(
                state,
                vec![
                    VaultOp::PendingOpCleared { op_id },
                    VaultOp::RotationFinished { scope: RotationScope::VaultKey },
                ],
            )
            .await
            {
                tracing::warn!(
                    code = %error.code(),
                    "the conflicted rotation could not be rolled back; leaving it resumable"
                );
                return;
            }
        }
    }
    match state.db.journal_entry(start.request_id) {
        Ok(Some(entry)) if entry.state == db::JournalState::Pending => {
            if let Err(error) = state.db.release_transaction(start.request_id) {
                tracing::warn!(code = error.code(), "could not release the rotation transaction");
            }
            if let Err(error) = state.db.mark_journal_failed(start.request_id, entry.updated_at) {
                tracing::warn!(code = error.code(), "could not mark the rotation journal failed");
            }
        }
        Ok(_) => {}
        Err(error) => tracing::warn!(code = error.code(), "could not read the rotation journal"),
    }
}

pub(crate) fn rotation_abort(state: &mut CoreState) {
    state.rotation_in_progress = false;
}

pub(crate) async fn rotate_inner(
    state: &mut CoreState,
    request_id: RequestId,
    password: &[u8],
    resume_state: Option<&str>,
    resume_lookups: &[String],
) -> Result<CommandResult, AppError> {
    let search = rotation_search(state).await?;
    let discovered = rotation_discover(search, password).await?;
    let start =
        rotation_prepare(state, request_id, discovered, resume_state, resume_lookups).await?;
    let run = match rotation_run(&start, password).await {
        Ok(run) => run,
        Err(error) => {
            rotation_abort(state);
            return Err(error);
        }
    };
    rotation_finish(state, start, run).await
}

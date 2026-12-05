//! Vault key rotation phases.

use crypto::{
    derive_recovery_lookup, open_envelope, seal_envelope, seal_recovery_copy, ContainerHeader,
    EnvelopeKeys, KeyPurpose, RecoveryKey, SecretKey, VersionedKey,
};
use protocol::{CommandResult, RecoveryKeySet, SecretString};
use types::{
    EnvelopeRevision, KeyVersion, PendingVaultOpKind, PendingVaultOpSummary, RequestId,
    RotationScope, VaultOp, VaultRevision,
};
use vault::{EnvelopeObjectName, SnapshotObjectName};

use crate::commit::{
    apply_record, check_vault_object_size, decode_limits, encode_options, load_store, now,
    update_sync_state,
};
use crate::error::AppError;
use crate::ids::new_uuid;
use crate::objects::VaultStore;
use crate::state::CoreState;
use crate::vault_common::{argon2_limits, argon2_policy, emit_recovery, emit_sync};
use crate::vault_recovery::prune_stale_recovery;

const MAX_ROTATION_CONVERGENCE: u32 = 8;

async fn write_rotation_snapshot(
    state: &mut CoreState,
    store: &VaultStore,
    new_version: KeyVersion,
    new_key: &SecretKey,
    envelope_revision: EnvelopeRevision,
) -> Result<provider_api::ObjectInfo, AppError> {
    let revision = state.session_state()?.revision();
    let mut payload = state.session_state()?.to_snapshot_payload(now(state)?);
    payload.vault_key_version = new_version;
    let snapshot_name = SnapshotObjectName::new(revision);
    let snapshot_bytes = vault::encode_snapshot(
        &snapshot_name,
        &payload,
        new_key,
        &encode_options(state),
        &mut state.rng,
    )?;
    check_vault_object_size(state, &snapshot_bytes)?;
    let uploaded = store.upload_vault_object(&snapshot_name.to_string(), &snapshot_bytes).await?;
    let new_state = vault::VaultState::from_snapshot(payload)?;
    if let Some(session) = state.session.as_mut() {
        session.state = new_state;
        session.envelope_revision = envelope_revision;
    }
    Ok(uploaded)
}

async fn apply_newer_rotation_records(
    state: &mut CoreState,
    store: &VaultStore,
    keys: &EnvelopeKeys,
    candidates: &[sync::RevisionCandidate],
    above: VaultRevision,
) -> Result<(), AppError> {
    let mut revisions: Vec<u64> = candidates
        .iter()
        .map(|candidate| candidate.name.revision().0)
        .filter(|revision| *revision > above.0)
        .collect();
    revisions.sort_unstable();
    revisions.dedup();
    let vault_id = state.session_state()?.vault_id();
    let mut expected = above.0.saturating_add(1);
    for revision in revisions {
        if revision > expected {
            return Err(AppError::SyncPaused);
        }
        let winner = sync::select_revision_winner(candidates, VaultRevision(revision))
            .ok_or(AppError::SyncPaused)?;
        let bytes = store.download(&winner.object).await?;
        let header = ContainerHeader::decode(&bytes)?;
        let key_version = header.key_version();
        let key = keys
            .key_for_version(KeyPurpose::Vault, key_version)
            .map_err(|_| AppError::SyncStaleKey)?;
        let record = vault::decode_change_record(
            &winner.name,
            key,
            key_version,
            vault_id,
            &bytes,
            &decode_limits(state),
        )?;
        apply_record(state, &record)?;
        state.applied.record(record.revision, winner.name)?;
        update_sync_state(state, record.revision, record.created_at)?;
        expected = revision.saturating_add(1);
    }
    Ok(())
}

async fn converge_rotation_snapshot(
    state: &mut CoreState,
    store: &VaultStore,
    new_version: KeyVersion,
    new_key: &SecretKey,
    envelope_revision: EnvelopeRevision,
) -> Result<(VaultRevision, provider_api::ObjectInfo), AppError> {
    let keys = state.load_keys()?;
    let mut uploaded =
        write_rotation_snapshot(state, store, new_version, new_key, envelope_revision).await?;
    for _ in 0..MAX_ROTATION_CONVERGENCE {
        let revision = state.session_state()?.revision();
        let candidates = store.change_records().await?;
        if !candidates.iter().any(|candidate| candidate.name.revision().0 > revision.0) {
            return Ok((revision, uploaded));
        }
        apply_newer_rotation_records(state, store, &keys, &candidates, revision).await?;
        uploaded =
            write_rotation_snapshot(state, store, new_version, new_key, envelope_revision).await?;
    }
    let revision = state.session_state()?.revision();
    let candidates = store.change_records().await?;
    if candidates.iter().any(|candidate| candidate.name.revision().0 > revision.0) {
        return Err(AppError::SyncPaused);
    }
    Ok((revision, uploaded))
}

fn rotation_step(state: Option<&str>) -> u8 {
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

pub(crate) async fn rotate_inner(
    state: &mut CoreState,
    request_id: RequestId,
    password: &[u8],
    resume_state: Option<&str>,
    resume_lookups: &[String],
) -> Result<CommandResult, AppError> {
    let vault_id = state.session_state()?.vault_id();
    let step = rotation_step(resume_state);
    let store = load_store(state).await?;
    let envelopes = store.envelopes().await?;
    let selected = sync::select_envelope(&envelopes).ok_or(AppError::VaultNotFound)?;
    let envelope_bytes = store.download(&selected.object).await?;
    let opened = match open_envelope(password, &envelope_bytes, &argon2_limits(state)) {
        Ok(opened) => opened,
        Err(crypto::Error::Aead) => return Err(AppError::InvalidPassword),
        Err(error) => return Err(AppError::Crypto(error)),
    };
    let current_revision = opened.revision();
    let keys = opened.into_keys();
    // Persist "not acknowledged" after password verification and before the
    // first prune/upload so a crash between them still prompts after relaunch.
    state.db.set_recovery_acknowledged(vault_id, false)?;
    let device_id = state.device_id;
    let current_version = keys
        .vault_keys()
        .iter()
        .max_by_key(|entry| entry.version().0)
        .map(|entry| entry.version())
        .unwrap_or(KeyVersion(1));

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

    let (new_version, new_key) = if step <= 1 {
        let version =
            KeyVersion(current_version.0.checked_add(1).ok_or(AppError::InvalidErrorCode)?);
        (version, SecretKey::generate(&mut state.rng)?)
    } else {
        (current_version, keys.key_for_version(KeyPurpose::Vault, current_version)?.duplicate())
    };

    let mut envelope_revision = current_revision;
    if step <= 1 {
        let current_key = keys.key_for_version(KeyPurpose::Vault, current_version)?.duplicate();
        let dual = EnvelopeKeys::new(
            vec![
                VersionedKey::new(current_version, current_key),
                VersionedKey::new(new_version, new_key.duplicate()),
            ],
            keys.file_keys()
                .iter()
                .map(|entry| VersionedKey::new(entry.version(), entry.key().duplicate()))
                .collect(),
        )?;
        envelope_revision = EnvelopeRevision(current_revision.0.saturating_add(1));
        let dual_envelope = seal_envelope(
            password,
            envelope_revision,
            &dual,
            &argon2_policy(state),
            &argon2_limits(state),
            &mut state.rng,
        )?;
        store
            .publish_envelope(
                &EnvelopeObjectName::new(envelope_revision).to_string(),
                &dual_envelope,
            )
            .await?;
        state.save_keys(&dual)?;
        state.persist_key_journal(
            request_id,
            db::JournalKind::VaultKeyRotation,
            "dual_key_envelope_uploaded",
            &[],
        )?;
    } else {
        state.save_keys(&keys)?;
    }

    if step <= 3 {
        let (revision, uploaded_snapshot) =
            converge_rotation_snapshot(state, &store, new_version, &new_key, envelope_revision)
                .await?;
        state.persist_key_journal(
            request_id,
            db::JournalKind::VaultKeyRotation,
            "new_snapshot_written",
            &[],
        )?;
        for (_, object) in store.snapshots().await? {
            if object.provider_object_id != uploaded_snapshot.provider_object_id {
                store.delete(&object).await?;
            }
        }
        for candidate in store.change_records().await? {
            if candidate.name.revision() <= revision {
                store.delete(&candidate.object).await?;
            }
        }
        state.persist_key_journal(
            request_id,
            db::JournalKind::VaultKeyRotation,
            "old_key_objects_removed",
            &[],
        )?;
    }

    let single = EnvelopeKeys::new(
        vec![VersionedKey::new(new_version, new_key.duplicate())],
        keys.file_keys()
            .iter()
            .map(|entry| VersionedKey::new(entry.version(), entry.key().duplicate()))
            .collect(),
    )?;
    let single_revision = if step <= 4 {
        EnvelopeRevision(envelope_revision.0.saturating_add(1))
    } else {
        current_revision
    };
    if step <= 4 {
        let single_envelope = seal_envelope(
            password,
            single_revision,
            &single,
            &argon2_policy(state),
            &argon2_limits(state),
            &mut state.rng,
        )?;
        store
            .publish_envelope(
                &EnvelopeObjectName::new(single_revision).to_string(),
                &single_envelope,
            )
            .await?;
        state.persist_key_journal(
            request_id,
            db::JournalKind::VaultKeyRotation,
            "single_key_envelope_uploaded",
            &[],
        )?;
    }

    if step <= 5 {
        crate::commit::commit_ops(
            state,
            vec![
                VaultOp::PendingOpCleared { op_id: rotation_op_id.ok_or(AppError::SyncPaused)? },
                VaultOp::RotationFinished { scope: RotationScope::VaultKey },
            ],
        )
        .await?;
        crate::commit::after_commit(state).await;
        state.persist_key_journal(
            request_id,
            db::JournalKind::VaultKeyRotation,
            "rotation_finished",
            &[],
        )?;
    }

    for candidate in store.envelopes().await? {
        if candidate.name.revision() != single_revision {
            store.delete(&candidate.object).await?;
        }
    }

    if step <= 6 {
        prune_stale_recovery(state, &store).await?;
    } else {
        for lookup in resume_lookups {
            if let Some(object) = store.find_recovery(lookup).await? {
                store.delete(&object).await?;
            }
        }
    }
    let recovery_keys = [
        RecoveryKey::generate(&mut state.rng)?,
        RecoveryKey::generate(&mut state.rng)?,
        RecoveryKey::generate(&mut state.rng)?,
        RecoveryKey::generate(&mut state.rng)?,
        RecoveryKey::generate(&mut state.rng)?,
    ];
    let lookups = recovery_keys
        .each_ref()
        .map(derive_recovery_lookup)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    for (recovery, lookup) in recovery_keys.iter().zip(&lookups) {
        let copy = seal_recovery_copy(&single, recovery, &mut state.rng)?;
        store.upload_recovery_object(&lookup.to_lower_hex(), &copy).await?;
    }
    let lookup_texts: Vec<String> = lookups.iter().map(|lookup| lookup.to_lower_hex()).collect();
    state.db.set_recovery_lookups(&lookup_texts)?;
    state.persist_key_journal(
        request_id,
        db::JournalKind::VaultKeyRotation,
        "recovery_set_replaced",
        &lookup_texts,
    )?;
    state.finish_key_journal(
        request_id,
        db::JournalKind::VaultKeyRotation,
        "done",
        &lookup_texts,
    )?;
    let recovery_secrets = recovery_keys.each_ref().map(|key| SecretString::new(key.encode()));
    if let Some(session) = state.session.as_mut() {
        session.envelope_revision = single_revision;
    }
    state.save_keys(&single)?;
    let _ = crate::backup::mirror(state).await;
    state.set_recovery_present(5);
    emit_recovery(state, 5);
    let revision = state.session_state()?.revision();
    emit_sync(state, Some(revision));
    Ok(CommandResult::VaultKeyRotated {
        key_version: new_version,
        envelope_revision: single_revision,
        recovery_keys: Some(RecoveryKeySet::new(recovery_secrets)),
    })
}

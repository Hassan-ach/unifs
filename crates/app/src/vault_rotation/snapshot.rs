use crypto::{ContainerHeader, EnvelopeKeys, KeyPurpose, SecretKey};
use types::{EnvelopeRevision, KeyVersion, VaultRevision};
use vault::SnapshotObjectName;

use crate::commit::{
    apply_record, check_vault_object_size, decode_limits, encode_options, now, update_sync_state,
};
use crate::error::AppError;
use crate::objects::VaultStore;
use crate::state::CoreState;

const MAX_ROTATION_CONVERGENCE: u32 = 8;

pub(super) async fn write_rotation_snapshot(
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

pub(super) async fn apply_newer_rotation_records(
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

pub(super) async fn converge_rotation_snapshot(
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

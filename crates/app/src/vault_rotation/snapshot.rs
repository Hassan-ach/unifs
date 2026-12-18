use std::sync::Arc;

use crypto::{ContainerHeader, EnvelopeKeys, KeyPurpose, SecretKey};
use support::Clock;
use types::{KeyVersion, VaultId, VaultRevision};
use vault::SnapshotObjectName;

use crate::commit::ensure_within_decode_limit;
use crate::error::AppError;
use crate::objects::VaultStore;
use crate::ports::AppRng;

const MAX_ROTATION_CONVERGENCE: u32 = 8;

pub(super) struct RotationWorking {
    pub(super) session: vault::VaultState,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) rng: AppRng,
    pub(super) encode: vault::EncodeOptions,
    pub(super) decode: vault::DecodeLimits,
    pub(super) decode_limit: usize,
    pub(super) vault_id: VaultId,
    pub(super) records: Vec<(types::ChangeRecordHeader, vault::ChangeRecordName)>,
}

async fn write_rotation_snapshot(
    working: &mut RotationWorking,
    store: &VaultStore,
    new_version: KeyVersion,
    new_key: &SecretKey,
) -> Result<provider_api::ObjectInfo, AppError> {
    let revision = working.session.revision();
    let mut payload = working.session.to_snapshot_payload(working.clock.now()?);
    payload.vault_key_version = new_version;
    let snapshot_name = SnapshotObjectName::new(revision);
    let snapshot_bytes = vault::encode_snapshot(
        &snapshot_name,
        &payload,
        new_key,
        &working.encode,
        &mut working.rng,
    )?;
    ensure_within_decode_limit(&snapshot_bytes, working.decode_limit)?;
    let uploaded = store.upload_vault_object(&snapshot_name.to_string(), &snapshot_bytes).await?;
    working.session = vault::VaultState::from_snapshot(payload)?;
    Ok(uploaded)
}

async fn apply_newer_rotation_records(
    working: &mut RotationWorking,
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
            working.vault_id,
            &bytes,
            &working.decode,
        )?;
        let next = working.session.clone().apply_change_record(&record)?;
        working.session = next;
        working.records.push((record, winner.name));
        expected = revision.saturating_add(1);
    }
    Ok(())
}

pub(super) async fn converge_rotation_snapshot(
    working: &mut RotationWorking,
    store: &VaultStore,
    keys: &EnvelopeKeys,
    new_version: KeyVersion,
    new_key: &SecretKey,
) -> Result<(VaultRevision, provider_api::ObjectInfo), AppError> {
    let mut uploaded = write_rotation_snapshot(working, store, new_version, new_key).await?;
    for _ in 0..MAX_ROTATION_CONVERGENCE {
        let revision = working.session.revision();
        let candidates = store.change_records().await?;
        if !candidates.iter().any(|candidate| candidate.name.revision().0 > revision.0) {
            return Ok((revision, uploaded));
        }
        apply_newer_rotation_records(working, store, keys, &candidates, revision).await?;
        uploaded = write_rotation_snapshot(working, store, new_version, new_key).await?;
    }
    let revision = working.session.revision();
    let candidates = store.change_records().await?;
    if candidates.iter().any(|candidate| candidate.name.revision().0 > revision.0) {
        return Err(AppError::SyncPaused);
    }
    Ok((revision, uploaded))
}

use std::collections::{BTreeMap, BTreeSet};

use crypto::KeyPurpose;
use provider_api::ObjectInfo;
use types::VaultRevision;
use vault::{plan_compaction, ChangeRecordName, CompactionPolicy, SnapshotObjectName, SnapshotRef};

use crate::commit::{check_vault_object_size, encode_options, load_store, now};
use crate::error::AppError;
use crate::state::CoreState;

pub(crate) async fn maybe_compact(state: &mut CoreState) -> Result<(), AppError> {
    let (live_revision, key_version, snapshot_state) = match state.session.as_ref() {
        Some(session) if session.state.open_rotation().is_none() => {
            (session.state.revision(), session.state.vault_key_version(), session.state.clone())
        }
        _ => return Ok(()),
    };
    let keys = state.load_keys()?;
    let store = load_store(state).await?;
    let snapshot_list = store.snapshots().await?;
    let snapshots = snapshot_list
        .iter()
        .map(|(name, object)| {
            let unix_ms = match object.created_at.parsed_unix_ms {
                Some(unix_ms) => unix_ms,
                None => {
                    tracing::warn!(
                        "a snapshot timestamp could not be parsed; age-based compaction ignores it"
                    );
                    i64::MAX
                }
            };
            SnapshotRef::new(*name, types::Timestamp { unix_ms })
        })
        .collect::<Vec<_>>();
    let candidates = store.change_records().await?;
    let revisions: BTreeSet<u64> =
        candidates.iter().map(|candidate| candidate.name.revision().0).collect();
    let records: Vec<ChangeRecordName> = revisions
        .into_iter()
        .filter_map(|revision| {
            sync::select_revision_winner(&candidates, VaultRevision(revision))
                .map(|winner| winner.name)
        })
        .collect();
    let policy = CompactionPolicy::new(
        state.config.compaction_max_records(),
        state.config.compaction_max_age(),
        state.config.compaction_keep_snapshots(),
    )?;
    let plan = plan_compaction(&policy, now(state)?, &snapshots, &records, live_revision)?;
    if plan.is_empty() {
        return Ok(());
    }
    if let Some(name) = plan.snapshot_to_write() {
        let payload = snapshot_state.to_snapshot_payload(now(state)?);
        let key = keys.key_for_version(KeyPurpose::Vault, key_version)?;
        let bytes =
            vault::encode_snapshot(&name, &payload, key, &encode_options(state), &mut state.rng)?;
        check_vault_object_size(state, &bytes)?;
        let uploaded = store.upload_vault_object(&name.to_string(), &bytes).await?;
        let object_id = provider_api::ProviderObjectId::parse_bytes(&uploaded.provider_object_id)
            .map_err(AppError::Types)?;
        let info = store.provider.stat(&object_id).await?;
        if info.size != u64::try_from(bytes.len()).unwrap_or(u64::MAX) {
            return Err(AppError::VaultCorrupt);
        }
        if let Some(checksum) = &info.checksum {
            if checksum != &storage::md5_hash(&bytes) {
                return Err(AppError::VaultCorrupt);
            }
        }
        let stored = store.download(&uploaded).await?;
        let vault_id = state.context_vault_id().ok_or(AppError::VaultLocked)?;
        vault::decode_snapshot(&name, key, vault_id, &stored, &crate::commit::decode_limits(state))
            .map_err(|_| AppError::VaultCorrupt)?;
    } else if !plan.change_records_to_delete().is_empty() {
        let target = vault::SnapshotObjectName::new(live_revision);
        let object = store
            .snapshots()
            .await?
            .into_iter()
            .find(|(name, _)| *name == target)
            .map(|(_, object)| object)
            .ok_or(AppError::VaultCorrupt)?;
        let bytes = store.download(&object).await?;
        let key = keys.key_for_version(KeyPurpose::Vault, key_version)?;
        let vault_id = state.context_vault_id().ok_or(AppError::VaultLocked)?;
        vault::decode_snapshot(
            &target,
            key,
            vault_id,
            &bytes,
            &crate::commit::decode_limits(state),
        )
        .map_err(|_| AppError::VaultCorrupt)?;
    }
    let record_objects: BTreeMap<ChangeRecordName, ObjectInfo> =
        candidates.iter().map(|candidate| (candidate.name, candidate.object.clone())).collect();
    for name in plan.change_records_to_delete() {
        if let Some(object) = record_objects.get(name) {
            store.delete(object).await?;
        }
    }
    let snapshot_objects: BTreeMap<SnapshotObjectName, ObjectInfo> =
        snapshot_list.into_iter().collect();
    for name in plan.snapshots_to_delete() {
        if let Some(object) = snapshot_objects.get(name) {
            store.delete(object).await?;
        }
    }
    state.applied = state.applied.prune_below(live_revision);
    Ok(())
}

use std::collections::BTreeMap;

use unifs_crypto::KeyPurpose;
use unifs_vault::{plan_compaction, ChangeRecordName, CompactionPolicy, SnapshotRef};

use crate::commit::{encode_options, load_store, now};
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
    let snapshots = store
        .snapshots()
        .await?
        .into_iter()
        .map(|(name, object)| {
            SnapshotRef::new(
                name,
                unifs_types::Timestamp { unix_ms: object.created_at.parsed_unix_ms.unwrap_or(0) },
            )
        })
        .collect::<Vec<_>>();
    let candidates = store.change_records().await?;
    let mut winners: BTreeMap<u64, ChangeRecordName> = BTreeMap::new();
    for candidate in &candidates {
        let revision = candidate.name.revision().0;
        winners
            .entry(revision)
            .and_modify(|current| {
                if candidate.object.created_at < store_change_time(current, &candidates) {
                    *current = candidate.name;
                }
            })
            .or_insert(candidate.name);
    }
    let records: Vec<ChangeRecordName> = winners.into_values().collect();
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
        let bytes = unifs_vault::encode_snapshot(
            &name,
            &payload,
            key,
            &encode_options(state),
            &mut state.rng,
        )?;
        store.upload_vault_object(&name.to_string(), &bytes).await?;
    }
    for name in plan.change_records_to_delete() {
        if let Some(object) =
            store.change_records().await?.into_iter().find(|candidate| candidate.name == *name)
        {
            store.delete(&object.object).await?;
        }
    }
    for name in plan.snapshots_to_delete() {
        if let Some((_, object)) =
            store.snapshots().await?.into_iter().find(|(snapshot, _)| snapshot == name)
        {
            store.delete(&object).await?;
        }
    }
    Ok(())
}

fn store_change_time(
    name: &ChangeRecordName,
    candidates: &[unifs_sync::RevisionCandidate],
) -> unifs_types::ProviderTimestamp {
    candidates
        .iter()
        .find(|candidate| candidate.name == *name)
        .map(|candidate| candidate.object.created_at.clone())
        .unwrap_or_else(|| unifs_types::ProviderTimestamp::from_provider_string(String::new()))
}

use std::collections::{BTreeMap, BTreeSet};

use crypto::{EnvelopeKeys, KeyPurpose};
use provider_api::ObjectInfo;
use types::{KeyVersion, Timestamp, VaultId, VaultRevision};
use vault::{
    plan_compaction, ChangeRecordName, CompactionPolicy, DecodeLimits, EncodeOptions,
    SnapshotObjectName, SnapshotRef, VaultState,
};

use crate::commit::{decode_limits, encode_options, load_store, now};
use crate::error::AppError;
use crate::objects::VaultStore;
use crate::ports::AppRng;
use crate::state::CoreState;

pub(crate) struct CompactionContext {
    snapshot_state: VaultState,
    live_revision: VaultRevision,
    key_version: KeyVersion,
    keys: EnvelopeKeys,
    store: VaultStore,
    policy: CompactionPolicy,
    now: Timestamp,
    vault_id: VaultId,
    decode_limits: DecodeLimits,
    encode_options: EncodeOptions,
    decode_limit: usize,
    rng: AppRng,
}

pub(crate) async fn prepare(state: &mut CoreState) -> Result<Option<CompactionContext>, AppError> {
    let (live_revision, key_version, snapshot_state) = match state.session.as_ref() {
        Some(session) if session.state.open_rotation().is_none() => {
            (session.state.revision(), session.state.vault_key_version(), session.state.clone())
        }
        _ => return Ok(None),
    };
    let keys = state.load_keys()?;
    let store = load_store(state).await?;
    let policy = CompactionPolicy::new(
        state.config.compaction_max_records(),
        state.config.compaction_max_age(),
        state.config.compaction_keep_snapshots(),
    )?;
    let vault_id = state.context_vault_id().ok_or(AppError::VaultLocked)?;
    Ok(Some(CompactionContext {
        snapshot_state,
        live_revision,
        key_version,
        keys,
        store,
        policy,
        now: now(state)?,
        vault_id,
        decode_limits: decode_limits(state),
        encode_options: encode_options(state),
        decode_limit: usize::try_from(state.config.vault_decode_limit_bytes())
            .unwrap_or(usize::MAX),
        rng: state.rng.clone(),
    }))
}

pub(crate) async fn run(context: &CompactionContext) -> Result<(), AppError> {
    let snapshot_list = context.store.snapshots().await?;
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
    let candidates = context.store.change_records().await?;
    let revisions: BTreeSet<u64> =
        candidates.iter().map(|candidate| candidate.name.revision().0).collect();
    let records: Vec<ChangeRecordName> = revisions
        .into_iter()
        .filter_map(|revision| {
            sync::select_revision_winner(&candidates, VaultRevision(revision))
                .map(|winner| winner.name)
        })
        .collect();
    let plan =
        plan_compaction(&context.policy, context.now, &snapshots, &records, context.live_revision)?;
    if plan.is_empty() {
        return Ok(());
    }
    let mut rng = context.rng.clone();
    if let Some(name) = plan.snapshot_to_write() {
        let payload = context.snapshot_state.to_snapshot_payload(context.now);
        let key = context.keys.key_for_version(KeyPurpose::Vault, context.key_version)?;
        let bytes =
            vault::encode_snapshot(&name, &payload, key, &context.encode_options, &mut rng)?;
        crate::commit::ensure_within_decode_limit(&bytes, context.decode_limit)?;
        let uploaded = context.store.upload_vault_object(&name.to_string(), &bytes).await?;
        let object_id = provider_api::ProviderObjectId::parse_bytes(&uploaded.provider_object_id)
            .map_err(AppError::Types)?;
        let info = context.store.provider.stat(&object_id).await?;
        if info.size != u64::try_from(bytes.len()).unwrap_or(u64::MAX) {
            return Err(AppError::VaultCorrupt);
        }
        if let Some(checksum) = &info.checksum {
            if checksum != &storage::md5_hash(&bytes) {
                return Err(AppError::VaultCorrupt);
            }
        }
        let stored = context.store.download(&uploaded).await?;
        vault::decode_snapshot(&name, key, context.vault_id, &stored, &context.decode_limits)
            .map_err(|_| AppError::VaultCorrupt)?;
    } else if !plan.change_records_to_delete().is_empty() {
        let target = vault::SnapshotObjectName::new(context.live_revision);
        let object = context
            .store
            .snapshots()
            .await?
            .into_iter()
            .find(|(name, _)| *name == target)
            .map(|(_, object)| object)
            .ok_or(AppError::VaultCorrupt)?;
        let bytes = context.store.download(&object).await?;
        let key = context.keys.key_for_version(KeyPurpose::Vault, context.key_version)?;
        vault::decode_snapshot(&target, key, context.vault_id, &bytes, &context.decode_limits)
            .map_err(|_| AppError::VaultCorrupt)?;
    }
    let record_objects: BTreeMap<ChangeRecordName, ObjectInfo> =
        candidates.iter().map(|candidate| (candidate.name, candidate.object.clone())).collect();
    for name in plan.change_records_to_delete() {
        if let Some(object) = record_objects.get(name) {
            context.store.delete(object).await?;
        }
    }
    let snapshot_objects: BTreeMap<SnapshotObjectName, ObjectInfo> =
        snapshot_list.into_iter().collect();
    for name in plan.snapshots_to_delete() {
        if let Some(object) = snapshot_objects.get(name) {
            context.store.delete(object).await?;
        }
    }
    Ok(())
}

pub(crate) fn finish(state: &mut CoreState, context: &CompactionContext) {
    state.applied = state.applied.prune_below(context.live_revision);
}

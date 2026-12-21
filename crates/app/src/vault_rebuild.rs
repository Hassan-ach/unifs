use std::collections::BTreeMap;

use crypto::{ContainerHeader, EnvelopeKeys, KeyPurpose};
use protocol::{CommandResult, GlobalEvent, RecoveryKeySet, SyncStateChanged, UnlockMethod};
use types::{AccountId, AccountRecord, EnvelopeRevision, SnapshotPayload, VaultId, VaultRevision};

use crate::commit::{decode_limits, now};
use crate::envelope_guard::record_envelope_revision;
use crate::error::AppError;
use crate::objects::VaultStore;
use crate::state::{CoreState, VaultSession};
use crate::vault_common::{argon2_limits, emit_recovery, emit_sync, emit_unlocked, store_for};
use crate::vault_rebind::{store_account_id, PreparedRebind, RebindSession};
use crate::vault_recovery::count_recovery;

pub(crate) struct EnvelopeSearch {
    entries: Vec<(AccountId, VaultStore)>,
    last_error: Option<AppError>,
    limits: crypto::Argon2Limits,
}

pub(crate) struct DiscoveredEnvelope {
    pub(crate) store: VaultStore,
    pub(crate) keys: EnvelopeKeys,
    pub(crate) revision: EnvelopeRevision,
}

pub(crate) fn vault_account_candidates(state: &CoreState) -> Result<Vec<AccountId>, AppError> {
    if state.vault_id.is_some() {
        return Ok(vec![state.master_account_id()?]);
    }
    let mut ids: Vec<_> = state.pending.keys().copied().collect();
    ids.extend(state.accounts.keys().copied());
    ids.sort();
    ids.dedup();
    Ok(ids)
}

pub(crate) async fn prepare_envelope_search(
    state: &mut CoreState,
) -> Result<EnvelopeSearch, AppError> {
    let candidates = vault_account_candidates(state)?;
    let limits = argon2_limits(state);
    let mut entries = Vec::new();
    let mut last_error = None;
    for account_id in candidates {
        match store_for(state, account_id).await {
            Ok(store) => entries.push((account_id, store)),
            Err(error) => last_error = Some(error),
        }
    }
    Ok(EnvelopeSearch { entries, last_error, limits })
}

pub(crate) async fn discover_envelope(
    search: EnvelopeSearch,
    password: &[u8],
) -> Result<DiscoveredEnvelope, AppError> {
    let EnvelopeSearch { entries, last_error, limits } = search;
    let mut saw_envelope = false;
    for (_, store) in &entries {
        let mut envelopes = store.envelopes().await?;
        envelopes.sort_by(|left, right| {
            right
                .name
                .revision()
                .cmp(&left.name.revision())
                .then_with(|| left.object.created_at.cmp(&right.object.created_at))
                .then_with(|| left.object.provider_object_id.cmp(&right.object.provider_object_id))
        });
        if !envelopes.is_empty() {
            saw_envelope = true;
        }
        for selected in envelopes {
            let bytes = store.download(&selected.object).await?;
            match selected.name.open(password, &bytes, &limits) {
                Ok(opened) => {
                    let revision = opened.revision();
                    return Ok(DiscoveredEnvelope {
                        store: store.clone(),
                        keys: opened.into_keys(),
                        revision,
                    });
                }
                Err(crypto::Error::Aead) => continue,
                Err(error) => return Err(AppError::Crypto(error)),
            }
        }
    }
    if saw_envelope {
        Err(AppError::InvalidPassword)
    } else if let Some(error) = last_error {
        Err(error)
    } else {
        Err(AppError::VaultNotFound)
    }
}

pub(crate) async fn find_bootstrap_snapshot(
    store: &VaultStore,
    keys: &EnvelopeKeys,
    known_vault_id: Option<VaultId>,
    limits: &vault::DecodeLimits,
) -> Result<SnapshotPayload, AppError> {
    let mut snapshot = None;
    for (name, object) in store.snapshots().await? {
        let bytes = store.download(&object).await?;
        let header = ContainerHeader::decode(&bytes)?;
        let vault_id = match known_vault_id {
            Some(vault_id) => vault_id,
            None => VaultId::from_uuid(uuid::Uuid::from_bytes(*header.binding_id().as_bytes())),
        };
        let key_version = header.key_version();
        let Ok(key) = keys.key_for_version(KeyPurpose::Vault, key_version) else {
            continue;
        };
        match vault::decode_snapshot(&name, key, vault_id, &bytes, limits) {
            Ok(payload) => {
                snapshot = Some(payload);
                break;
            }
            Err(_) => continue,
        }
    }
    snapshot.ok_or(AppError::VaultCorrupt)
}

pub(crate) struct RebuildDownload {
    pub(crate) records: Vec<types::ChangeRecordHeader>,
    pub(crate) winners: BTreeMap<u64, vault::ChangeRecordName>,
    pub(crate) truncated: bool,
    pub(crate) last_revision: VaultRevision,
    pub(crate) replay: vault::VaultState,
}

pub(crate) async fn download_rebuild(
    store: &VaultStore,
    keys: &EnvelopeKeys,
    vault_id: VaultId,
    snapshot: &SnapshotPayload,
    limits: &vault::DecodeLimits,
) -> Result<RebuildDownload, AppError> {
    let candidates = store.change_records().await?;
    let max_revision = candidates
        .iter()
        .map(|candidate| candidate.name.revision().0)
        .max()
        .unwrap_or(snapshot.revision.0);
    let mut records = Vec::new();
    let mut winners = BTreeMap::new();
    let mut truncated = false;
    let mut revision = snapshot.revision.0.saturating_add(1);
    while revision <= max_revision {
        let Some(winner) = sync::select_revision_winner(&candidates, VaultRevision(revision))
        else {
            truncated = true;
            break;
        };
        let bytes = store.download(&winner.object).await?;
        let header = ContainerHeader::decode(&bytes)?;
        let key_version = header.key_version();
        let Ok(key) = keys.key_for_version(KeyPurpose::Vault, key_version) else {
            truncated = true;
            break;
        };
        match vault::decode_change_record(&winner.name, key, key_version, vault_id, &bytes, limits)
        {
            Ok(record) => {
                winners.insert(revision, winner.name);
                records.push(record);
                revision = revision.saturating_add(1);
            }
            Err(_) => {
                truncated = true;
                break;
            }
        }
    }
    let replay = vault::replay(snapshot, &records)?;
    let last_revision = replay.revision();
    Ok(RebuildDownload { records, winners, truncated, last_revision, replay })
}

pub(crate) fn begin_rebind(
    state: &mut CoreState,
    snapshot: &SnapshotPayload,
    store: &VaultStore,
) -> Result<(VaultId, BTreeMap<AccountId, AccountRecord>, RebindSession), AppError> {
    if let Err(error) = state.restore_deferred() {
        tracing::warn!(
            code = error.code(),
            "deferred accounts could not be restored before the vault was rebuilt"
        );
    }
    let vault_id = snapshot.vault_id;
    let master = store_account_id(state, store)?;
    let snapshot_accounts: BTreeMap<_, _> =
        snapshot.accounts.iter().map(|record| (record.account_id, record.clone())).collect();
    let mut rebinds = RebindSession::begin(state, vault_id, master, Some(&snapshot_accounts))?;
    rebinds.restrict_to_snapshot(&snapshot_accounts);
    rebinds.commit(state)?;
    rebinds.snapshot_finalizations();
    rebinds.capture_key_state(state);
    state.vault_id = Some(vault_id);
    Ok((vault_id, snapshot_accounts, rebinds))
}

pub(crate) async fn begin_rebuild(
    state: &mut CoreState,
    store: &VaultStore,
    keys: &EnvelopeKeys,
) -> Result<(VaultId, SnapshotPayload, BTreeMap<AccountId, AccountRecord>, RebindSession), AppError>
{
    let limits = decode_limits(state);
    let snapshot = find_bootstrap_snapshot(store, keys, state.vault_id, &limits).await?;
    let (vault_id, snapshot_accounts, rebinds) = begin_rebind(state, &snapshot, store)?;
    Ok((vault_id, snapshot, snapshot_accounts, rebinds))
}

pub(crate) struct PreparedRebuild {
    pub(crate) count: u8,
    pub(crate) truncated: bool,
    pub(crate) last_revision: VaultRevision,
    pub(crate) prepared: Vec<PreparedRebind>,
    pub(crate) session: VaultSession,
    pub(crate) applied: sync::AppliedLog,
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn prepare_rebuild(
    state: &mut CoreState,
    store: &VaultStore,
    keys: &EnvelopeKeys,
    envelope_revision: EnvelopeRevision,
    snapshot: &SnapshotPayload,
    snapshot_accounts: &BTreeMap<AccountId, AccountRecord>,
    rebinds: &mut RebindSession,
    download: RebuildDownload,
) -> Result<PreparedRebuild, AppError> {
    let RebuildDownload { records, winners, truncated, last_revision, replay } = download;
    let at = now(state)?;
    let count = count_recovery(state, store).await?;
    let session = VaultSession { state: replay, envelope_revision };
    let applied = sync::AppliedLog::new(last_revision, winners)?;
    let mut prepared = Vec::new();
    for account_id in rebinds.account_ids() {
        let record = snapshot_accounts.get(&account_id).ok_or(AppError::AccountNotFound)?;
        prepared.push(rebinds.prepare_finished(state, account_id, record.role, Some(record))?);
    }
    state.save_keys(keys)?;
    let mut sync = state.db.sync_state()?;
    sync.remote_revision = Some(last_revision);
    sync.last_poll = Some(at);
    record_envelope_revision(&mut sync, envelope_revision);
    let outcome =
        state.db.rebuild_with_sync_state(snapshot, &records, state.device_id, at, Some(&sync))?;
    for asset in &outcome.thumbnails {
        let path = state.settings.cache_dir.join(&asset.thumb_ref);
        if let Some(parent) = path.parent() {
            state.files.ensure_dir(parent)?;
        }
        state.files.write(&path, &asset.bytes)?;
    }
    Ok(PreparedRebuild { count, truncated, last_revision, prepared, session, applied })
}

pub(crate) async fn publish_rebuilt(
    state: &mut CoreState,
    vault_id: VaultId,
    envelope_revision: EnvelopeRevision,
    method: UnlockMethod,
    recovery_keys: Option<RecoveryKeySet>,
    prepared: PreparedRebuild,
    rebinds: &mut RebindSession,
) -> Result<CommandResult, AppError> {
    let PreparedRebuild { count, truncated, last_revision, prepared, session, applied, .. } =
        prepared;
    state.session = Some(session);
    state.applied = applied;
    state.set_recovery_present(count);
    rebinds.finish(state, prepared);
    state.backup_due = true;
    emit_unlocked(state, vault_id);
    emit_recovery(state, count);
    emit_sync(state, Some(last_revision));
    if truncated {
        let _ = state.global.try_broadcast(GlobalEvent::SyncStateChanged(SyncStateChanged {
            state: protocol::SyncState::Conflict,
            last_synced_revision: Some(last_revision),
            pending_local_changes: state.operations.running_mutations(),
        }));
    }
    Ok(CommandResult::VaultUnlocked { vault_id, envelope_revision, method, recovery_keys })
}

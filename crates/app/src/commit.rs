use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use crypto::{ContainerHeader, KeyPurpose};
use sync::{prepare_change_record, rebase, resolve_revision_race, RevisionResolution};
use types::{ChangeRecordHeader, Timestamp, VaultOp, VaultRevision};
use vault::{decode_change_record, encode_change_record, DecodeLimits, EncodeOptions};

use crate::envelope_guard::record_envelope_revision;
use crate::error::AppError;
use crate::ids::derived_request;
use crate::objects::VaultStore;
use crate::state::CoreState;

pub(crate) async fn load_store(state: &mut CoreState) -> Result<VaultStore, AppError> {
    let master = state.master_account_id()?;
    let provider = state.provider(master)?;
    let vault_location = state.ensure_location(master, provider_api::LocationKind::Vault).await?;
    let recovery_location =
        state.ensure_location(master, provider_api::LocationKind::Recovery).await?;
    Ok(VaultStore {
        provider,
        vault_location,
        recovery_location,
        max_object_bytes: object_limit(state),
    })
}

pub(crate) fn encode_options(state: &CoreState) -> EncodeOptions {
    EncodeOptions::new(state.config.container_segment_size(), state.config.compression_zstd_level())
}

pub(crate) fn decode_limits(state: &CoreState) -> DecodeLimits {
    DecodeLimits::new(
        usize::try_from(state.config.vault_decode_limit_bytes()).unwrap_or(usize::MAX),
    )
}

pub(crate) fn object_limit(state: &CoreState) -> usize {
    usize::try_from(state.config.vault_object_limit_bytes()).unwrap_or(usize::MAX)
}

pub(crate) fn ensure_within_decode_limit(bytes: &[u8], limit: usize) -> Result<(), AppError> {
    if bytes.len() > limit {
        return Err(AppError::VaultCorrupt);
    }
    Ok(())
}

pub(crate) fn check_vault_object_size(state: &CoreState, bytes: &[u8]) -> Result<(), AppError> {
    ensure_within_decode_limit(
        bytes,
        usize::try_from(state.config.vault_decode_limit_bytes()).unwrap_or(usize::MAX),
    )
}

pub(crate) fn now(state: &CoreState) -> Result<Timestamp, AppError> {
    Ok(state.clock.now()?)
}

fn write_thumbnails(state: &CoreState, assets: &[db::ThumbnailAsset]) -> Result<(), AppError> {
    write_thumbnail_assets(&state.settings.cache_dir, state.files.as_ref(), assets)
}

fn remove_thumbnails(state: &CoreState, references: &[String]) -> Result<(), AppError> {
    for reference in references {
        state.files.remove(&state.settings.cache_dir.join(reference))?;
    }
    Ok(())
}

const THUMBS_DIR: &str = "thumbs";
const THUMB_SUFFIX: &str = ".thumb";

fn thumbnail_reference(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let node = name.strip_suffix(THUMB_SUFFIX)?;
    types::NodeId::parse_str(node).ok()?;
    Some(format!("{THUMBS_DIR}/{name}"))
}

pub(crate) fn sweep_thumbnail_cache(
    cache_dir: &Path,
    files: &dyn crate::ports::LocalFiles,
    database: &db::Database,
) {
    let referenced: HashSet<String> = match database.nodes() {
        Ok(nodes) => nodes.into_iter().filter_map(|row| row.thumb_ref).collect(),
        Err(error) => {
            tracing::warn!(code = error.code(), "thumbnail cache sweep skipped");
            return;
        }
    };
    let entries = match files.list_dir(&cache_dir.join(THUMBS_DIR)) {
        Ok(entries) => entries,
        Err(error) => {
            tracing::warn!(code = error.code(), "thumbnail cache sweep skipped");
            return;
        }
    };
    for path in entries {
        let Some(reference) = thumbnail_reference(&path) else { continue };
        if referenced.contains(&reference) {
            continue;
        }
        if let Err(error) = files.remove(&path) {
            tracing::warn!(code = error.code(), "thumbnail cache entry could not be removed");
        }
    }
}

pub(crate) fn write_thumbnail_assets(
    cache_dir: &std::path::Path,
    files: &dyn crate::ports::LocalFiles,
    assets: &[db::ThumbnailAsset],
) -> Result<(), AppError> {
    for asset in assets {
        let path = cache_dir.join(&asset.thumb_ref);
        if let Some(parent) = path.parent() {
            files.ensure_dir(parent)?;
        }
        files.write(std::path::Path::new(&path), &asset.bytes)?;
    }
    Ok(())
}

pub(crate) fn operation_ids(
    revision: VaultRevision,
    count: usize,
) -> Result<Vec<types::RequestId>, AppError> {
    (0..count)
        .map(|index| {
            let index = u32::try_from(index).map_err(|_| AppError::InvalidErrorCode)?;
            Ok(derived_request(revision.0, index))
        })
        .collect()
}

pub(crate) fn apply_record(
    state: &mut CoreState,
    record: &ChangeRecordHeader,
) -> Result<(), AppError> {
    let session = state.session.as_ref().ok_or(AppError::VaultLocked)?;
    if session.state.revision() >= record.revision {
        return Ok(());
    }
    let next = session.state.clone().apply_change_record(record)?;
    let ids = operation_ids(record.revision, record.operations.len())?;
    let at = now(state)?;
    let outcomes = state.db.apply_change_record(record, &ids, at)?;
    let mut assets = Vec::new();
    let mut removed = Vec::new();
    for outcome in outcomes {
        if let Some(asset) = outcome.thumbnail {
            assets.push(asset);
        }
        if let Some(reference) = outcome.removed_thumbnail {
            removed.push(reference);
        }
    }
    removed.retain(|reference| !assets.iter().any(|asset| &asset.thumb_ref == reference));
    if let Err(error) = write_thumbnails(state, &assets) {
        tracing::warn!(code = error.code(), "thumbnail cache write failed");
    }
    if let Err(error) = remove_thumbnails(state, &removed) {
        tracing::warn!(code = error.code(), "thumbnail cache removal failed");
    }
    if let Some(session) = state.session.as_mut() {
        session.state = next;
    }
    Ok(())
}

async fn apply_contiguous_winners(
    state: &mut CoreState,
    store: &VaultStore,
    keys: &crypto::EnvelopeKeys,
    pending_ops: &mut Vec<VaultOp>,
) -> Result<(), AppError> {
    loop {
        let base = state.session_state()?.revision();
        let target = VaultRevision(base.0.saturating_add(1));
        let candidates = store.change_records().await?;
        let Some(winner) = sync::select_revision_winner(&candidates, target) else {
            return Ok(());
        };
        let bytes = store.download(&winner.object).await?;
        let header = ContainerHeader::decode(&bytes)?;
        let key_version = header.key_version();
        let key = keys
            .key_for_version(KeyPurpose::Vault, key_version)
            .map_err(|_| AppError::SyncStaleKey)?;
        let vault_id = state.session_state()?.vault_id();
        let record = decode_change_record(
            &winner.name,
            key,
            key_version,
            vault_id,
            &bytes,
            &decode_limits(state),
        )?;
        apply_record(state, &record)?;
        state.applied.record(record.revision, winner.name)?;
        update_sync_state(state, record.revision)?;
        let after = state.session_state()?.clone();
        let plan = rebase(pending_ops, &record, &after)?;
        if !plan.is_mergeable() {
            return Err(AppError::RebaseConflict);
        }
        *pending_ops = plan.operations;
    }
}

fn mark_vault_commit_in_flight(
    state: &mut CoreState,
    operation: storage::OperationId,
    record_name: &str,
) -> Result<(), AppError> {
    let request = types::RequestId::from_uuid(uuid::Uuid::from_bytes(*operation.as_bytes()));
    let entry = state.db.journal_entry(request)?.ok_or(AppError::OperationNotFound)?;
    let mut record = crate::journal_codec::decode(&entry.payload)?;
    let storage::JournalRecord::Upload(journal) = &mut record else {
        return Err(AppError::OperationNotFound);
    };
    let at = now(state)?;
    {
        let storage = crate::storage_adapters::DbStoragePorts::new(
            state.db.clone(),
            Arc::clone(&state.clock),
        );
        storage::begin_vault_commit(journal, record_name.to_owned(), &storage, at)?;
    }
    Ok(())
}

pub(crate) async fn after_commit(state: &mut CoreState) {
    state.backup_due = true;
    state.compaction_due = true;
}

pub(crate) async fn commit_ops(
    state: &mut CoreState,
    operations: Vec<VaultOp>,
) -> Result<VaultRevision, AppError> {
    commit_ops_inner(state, operations, None, None).await
}

pub(crate) async fn commit_ops_for_upload(
    state: &mut CoreState,
    operations: Vec<VaultOp>,
    operation: storage::OperationId,
) -> Result<VaultRevision, AppError> {
    commit_ops_inner(state, operations, Some(operation), None).await
}

pub(crate) async fn commit_ops_tracked(
    state: &mut CoreState,
    operations: Vec<VaultOp>,
    intended: &mut Option<vault::ChangeRecordName>,
) -> Result<VaultRevision, AppError> {
    commit_ops_inner(state, operations, None, Some(intended)).await
}

async fn commit_ops_inner(
    state: &mut CoreState,
    operations: Vec<VaultOp>,
    upload: Option<storage::OperationId>,
    mut intended: Option<&mut Option<vault::ChangeRecordName>>,
) -> Result<VaultRevision, AppError> {
    if state.sync_paused {
        return Err(AppError::SyncPaused);
    }
    if operations.is_empty() {
        return Err(AppError::Sync(sync::Error::projection_apply()));
    }
    let keys = state.load_keys()?;
    let store = load_store(state).await?;
    let mut pending_ops = operations;
    loop {
        apply_contiguous_winners(state, &store, &keys, &mut pending_ops).await?;
        let (base_state, key_version) = {
            let session = state.session.as_ref().ok_or(AppError::VaultLocked)?;
            (session.state.clone(), session.state.vault_key_version())
        };
        let base_revision = base_state.revision();
        let intent = prepare_change_record(
            &base_state,
            state.device_id,
            pending_ops.clone(),
            state.clock.as_ref(),
            &mut state.rng,
        )?;
        let key = match keys.key_for_version(KeyPurpose::Vault, key_version) {
            Ok(key) => key,
            Err(_) if keys.vault_keys().iter().any(|entry| entry.version().0 > key_version.0) => {
                return Err(AppError::SyncStaleKey);
            }
            Err(error) => return Err(AppError::Crypto(error)),
        };
        let bytes = encode_change_record(
            &intent.name,
            &intent.record,
            key,
            key_version,
            &encode_options(state),
            &mut state.rng,
        )?;
        check_vault_object_size(state, &bytes)?;
        if let Some(operation) = upload {
            mark_vault_commit_in_flight(state, operation, &intent.name.to_string())?;
        }
        if let Some(observed) = intended.as_mut() {
            **observed = Some(intent.name);
        }
        let mut uploaded = store.upload_vault_object(&intent.name.to_string(), &bytes).await?;
        let envelopes = store.envelopes().await?;
        if let Some(latest) = sync::select_envelope(&envelopes) {
            let published = sync::EnvelopeHead {
                revision: state
                    .session
                    .as_ref()
                    .map(|session| session.envelope_revision)
                    .unwrap_or(types::EnvelopeRevision(0)),
                key_version,
            };
            let observed = match store.latest_snapshot_key_version().await? {
                Some(observed_version) => sync::EnvelopeHead {
                    revision: latest.name.revision(),
                    key_version: observed_version,
                },
                None => sync::EnvelopeHead {
                    revision: published.revision,
                    key_version: published.key_version,
                },
            };
            match sync::verify_commit(&published, &observed) {
                sync::CommitVerification::Current => {}
                sync::CommitVerification::ReencryptAndReupload { key_version: current_version } => {
                    match keys.key_for_version(KeyPurpose::Vault, current_version) {
                        Ok(current_key) => {
                            let stale_object_id =
                                types::ProviderObjectId::parse_bytes(&uploaded.provider_object_id)
                                    .map_err(AppError::Types)?;
                            store.provider.delete_object(&stale_object_id).await?;
                            let reencoded = encode_change_record(
                                &intent.name,
                                &intent.record,
                                current_key,
                                current_version,
                                &encode_options(state),
                                &mut state.rng,
                            )?;
                            check_vault_object_size(state, &reencoded)?;
                            uploaded = store
                                .upload_vault_object(&intent.name.to_string(), &reencoded)
                                .await?;
                        }
                        Err(_) => {
                            let object_id =
                                types::ProviderObjectId::parse_bytes(&uploaded.provider_object_id)
                                    .map_err(AppError::Types)?;
                            store.provider.delete_object(&object_id).await?;
                            return Err(AppError::SyncStaleKey);
                        }
                    }
                }
            }
        }
        let local = sync::change_record_candidate(&uploaded)?;
        let listed = store.change_records().await?;
        match resolve_revision_race(&local, &listed)? {
            RevisionResolution::Won { name } => {
                apply_record(state, &intent.record)?;
                state.applied.record(intent.record.revision, name)?;
                update_sync_state(state, intent.record.revision)?;
                return Ok(intent.record.revision);
            }
            RevisionResolution::Lost(lost) => {
                let object_id = types::ProviderObjectId::parse_bytes(&lost.delete_object_id)
                    .map_err(AppError::Types)?;
                store.provider.delete_object(&object_id).await?;
                let bytes = store.download(&lost.winner.object).await?;
                let header = ContainerHeader::decode(&bytes)?;
                let winner_key_version = header.key_version();
                let vault_id = base_state.vault_id();
                let key = keys.key_for_version(KeyPurpose::Vault, winner_key_version)?;
                let record = decode_change_record(
                    &lost.winner.name,
                    key,
                    winner_key_version,
                    vault_id,
                    &bytes,
                    &decode_limits(state),
                )?;
                apply_record(state, &record)?;
                state.applied.record(record.revision, lost.winner.name)?;
                update_sync_state(state, record.revision)?;
                let after = state.session.as_ref().ok_or(AppError::VaultLocked)?.state.clone();
                let plan = rebase(&pending_ops, &record, &after)?;
                if !plan.is_mergeable() {
                    return Err(AppError::RebaseConflict);
                }
                pending_ops = plan.operations;
                if pending_ops.is_empty() {
                    return Ok(record.revision);
                }
                if state.session_state()?.revision() <= base_revision {
                    return Err(AppError::RebaseConflict);
                }
            }
        }
    }
}

pub(crate) fn update_sync_state(
    state: &mut CoreState,
    revision: VaultRevision,
) -> Result<(), AppError> {
    let mut sync = state.db.sync_state()?;
    sync.remote_revision = Some(revision);
    sync.last_poll = Some(now(state)?);
    if let Some(session) = &state.session {
        record_envelope_revision(&mut sync, session.envelope_revision);
    }
    state.db.set_sync_state(&sync)?;
    Ok(())
}

#[cfg(test)]
mod tests;

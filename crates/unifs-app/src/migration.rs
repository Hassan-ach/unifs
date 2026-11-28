use std::collections::BTreeMap;
use std::sync::Arc;

use unifs_provider_api::{
    ByteRange, CancelFlag, MimeType, ObjectName, ProviderObjectId, StorageProvider,
};
use unifs_storage::{
    plan_migration, JournalStore, MigrationPart, MigrationSegment, RelocationEvent,
    RelocationJournal, RelocationKind, Reservation, ReservationStore,
};
use unifs_types::{
    AccountId, CloudObjectName, NodeId, PartIndex, PartRecord, PartStatus, RequestId, VaultOp,
};

use crate::commit::{commit_ops, now};
use crate::error::AppError;
use crate::state::CoreState;
use crate::storage_adapters::{account_spaces, DbStoragePorts};

const MIGRATION_TAG: u8 = 4;

fn transaction(request_id: RequestId, file_id: NodeId) -> unifs_storage::OperationId {
    crate::ids::operation_id(request_id, file_id, MIGRATION_TAG)
}

pub(crate) fn object_name(
    operation: unifs_storage::OperationId,
    index: u32,
) -> Result<CloudObjectName, AppError> {
    let mut bytes = *operation.as_bytes();
    let mixed = (u64::from(index)).to_le_bytes();
    for (slot, byte) in bytes.iter_mut().take(8).zip(mixed.iter()) {
        *slot ^= byte;
    }
    Ok(CloudObjectName::from_bytes(bytes))
}

async fn read_range(
    provider: &dyn StorageProvider,
    object_id: &ProviderObjectId,
    start: u64,
    length: u64,
) -> Result<Vec<u8>, AppError> {
    let cancel = CancelFlag::new();
    let mut body =
        provider.open_download(object_id, Some(ByteRange { start, max_len: length })).await?;
    let mut bytes = Vec::new();
    loop {
        let chunk = body.read_chunk(8 * 1024 * 1024, &cancel).await?;
        if chunk.is_empty() {
            break;
        }
        bytes.extend_from_slice(&chunk);
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > length {
            return Err(AppError::Storage(unifs_storage::Error::ProviderSizeMismatch {
                expected: length,
                actual: u64::try_from(bytes.len()).unwrap_or(u64::MAX),
            }));
        }
    }
    Ok(bytes)
}

async fn read_source_part(
    provider: &dyn StorageProvider,
    part: &PartRecord,
) -> Result<Vec<u8>, AppError> {
    let info = provider.stat(&part.provider_object_id).await?;
    unifs_storage::verify_part_metadata(part, &info)?;
    let bytes = read_range(provider, &part.provider_object_id, 0, part.byte_length).await?;
    let actual = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if actual != part.byte_length {
        return Err(AppError::Storage(unifs_storage::Error::DownloadShort {
            expected: part.byte_length,
            actual,
        }));
    }
    if let Some(recorded) = &part.app_hash {
        let computed = unifs_storage::hash_bytes(&unifs_storage::Blake3HasherFactory, &bytes);
        if &computed != recorded {
            return Err(AppError::Storage(unifs_storage::Error::AppHashMismatch));
        }
    }
    Ok(bytes)
}

#[allow(clippy::too_many_arguments)]
async fn copy_segment(
    destination: &dyn StorageProvider,
    source_bytes: &[u8],
    segment: &MigrationSegment,
    name: &ObjectName,
    cloud_name: CloudObjectName,
    piece_size: u32,
    cancel: &CancelFlag,
) -> Result<PartRecord, AppError> {
    let start = usize::try_from(segment.source_byte_offset)
        .map_err(|_| AppError::Storage(unifs_storage::Error::InvalidLayout))?;
    let end = start
        .checked_add(
            usize::try_from(segment.byte_length)
                .map_err(|_| AppError::Storage(unifs_storage::Error::InvalidLayout))?,
        )
        .ok_or(AppError::Storage(unifs_storage::Error::InvalidLayout))?;
    let bytes = source_bytes
        .get(start..end)
        .ok_or(AppError::Storage(unifs_storage::Error::InvalidLayout))?;
    let location = destination.ensure_location(unifs_provider_api::LocationKind::Data).await?;
    let caps = destination.capabilities()?;
    let mime = MimeType::from_bytes(b"application/octet-stream").map_err(AppError::Provider)?;
    let mut session = destination.begin_upload(&location, name, segment.byte_length, &mime).await?;
    let alignment = caps.piece_alignment.max(1);
    let piece = (u64::from(piece_size) / alignment).max(1) * alignment;
    let mut offset = 0u64;
    while offset < segment.byte_length {
        if cancel.is_cancelled() {
            return Err(AppError::OperationCancelled);
        }
        let remaining = segment.byte_length - offset;
        let length = remaining.min(piece);
        let start = usize::try_from(offset)
            .map_err(|_| AppError::Storage(unifs_storage::Error::InvalidLayout))?;
        let end = usize::try_from(offset + length)
            .map_err(|_| AppError::Storage(unifs_storage::Error::InvalidLayout))?;
        let slice =
            bytes.get(start..end).ok_or(AppError::Storage(unifs_storage::Error::InvalidLayout))?;
        session.send_piece(offset, slice, cancel).await?;
        offset = offset.saturating_add(length);
    }
    let info = session.finish().await?;
    if info.size != segment.byte_length {
        return Err(AppError::Storage(unifs_storage::Error::ProviderSizeMismatch {
            expected: segment.byte_length,
            actual: info.size,
        }));
    }
    let expected = unifs_storage::md5_hash(bytes);
    if let Some(checksum) = &info.checksum {
        if checksum != &expected {
            return Err(AppError::Storage(unifs_storage::Error::ChecksumMismatch));
        }
    }
    let provider_object_id =
        ProviderObjectId::parse_bytes(&info.provider_object_id).map_err(AppError::Types)?;
    let app_hash = unifs_storage::hash_bytes(&unifs_storage::Blake3HasherFactory, bytes);
    Ok(PartRecord {
        file_id: segment.file_id,
        part_index: PartIndex(0),
        byte_offset: segment.byte_offset,
        byte_length: segment.byte_length,
        account_id: segment.account_id,
        provider_object_id,
        cloud_object_name: cloud_name,
        provider_hash: info.checksum,
        app_hash: Some(app_hash),
        provider_modified_at: info.modified_at,
        status: PartStatus::Verified,
    })
}

fn merge_parts(kept: &[PartRecord], migrated: &[PartRecord]) -> Result<Vec<PartRecord>, AppError> {
    let mut parts: Vec<PartRecord> = kept.to_vec();
    parts.extend_from_slice(migrated);
    parts.sort_by_key(|part| (part.byte_offset, part.account_id));
    for (index, part) in parts.iter_mut().enumerate() {
        part.part_index = PartIndex(u32::try_from(index).map_err(|_| AppError::InvalidErrorCode)?);
    }
    Ok(parts)
}

pub(crate) async fn remove_secondary(
    state: &mut CoreState,
    request_id: RequestId,
    account_id: AccountId,
    cancel: &CancelFlag,
) -> Result<unifs_protocol::CommandResult, AppError> {
    state.session_state()?;
    if state
        .db
        .journal_entries(Some(unifs_db::JournalKind::Migration))?
        .iter()
        .any(|entry| entry.state == unifs_db::JournalState::Pending)
    {
        return Err(AppError::OperationInProgress);
    }
    state.db.account(account_id)?.ok_or(AppError::AccountNotFound)?;
    let parts: Vec<PartRecord> = state
        .db
        .projection()?
        .parts
        .into_iter()
        .filter(|part| part.account_id == account_id)
        .collect();
    if parts.is_empty() {
        return crate::accounts::finish_removal(state, account_id).await;
    }
    let provider_list: Vec<(AccountId, Arc<dyn StorageProvider>)> = state
        .accounts
        .iter()
        .filter(|(id, runtime)| **id != account_id && runtime.provider.is_some())
        .filter_map(|(id, runtime)| {
            runtime.provider.as_ref().map(|provider| (*id, Arc::clone(provider)))
        })
        .collect();
    let spaces = account_spaces(state, &provider_list).await?;
    let migration_parts: Vec<MigrationPart> = parts
        .iter()
        .map(|part| MigrationPart {
            file_id: part.file_id,
            part_index: part.part_index,
            byte_offset: part.byte_offset,
            byte_length: part.byte_length,
        })
        .collect();
    let plan = plan_migration(&migration_parts, &spaces)?;
    if plan.segments.is_empty() {
        return crate::accounts::finish_removal(state, account_id).await;
    }
    let first_part = parts.first().ok_or(AppError::NodeNotFound)?;
    let operation = transaction(request_id, first_part.file_id);
    let started = now(state)?;
    let journal = RelocationJournal::start(
        operation,
        RelocationKind::Migration,
        plan.segments.clone(),
        started,
    );
    let reservations = {
        let mut totals: BTreeMap<AccountId, u64> = BTreeMap::new();
        for segment in &plan.segments {
            *totals.entry(segment.account_id).or_insert(0) += segment.byte_length;
        }
        totals
    };
    let mut copied = Vec::new();
    let result: Result<(), AppError> = async {
        {
            let db_holder = std::sync::Mutex::new(&mut state.db);
            let storage = DbStoragePorts::new(&db_holder, Arc::clone(&state.clock));
            storage.save(&unifs_storage::JournalRecord::Relocation(journal.clone()))?;
            for (destination, bytes) in &reservations {
                storage.set(&Reservation {
                    transaction_id: operation,
                    account_id: *destination,
                    bytes: *bytes,
                })?;
            }
        }
        let mut verified: Option<((NodeId, PartIndex), Vec<u8>)> = None;
        for (index, segment) in plan.segments.iter().enumerate() {
            if cancel.is_cancelled() {
                return Err(AppError::OperationCancelled);
            }
            let source = state.provider(account_id)?;
            let destination = state.provider(segment.account_id)?;
            let key = (segment.file_id, segment.source_part_index);
            if verified.as_ref().is_none_or(|(cached, _)| cached != &key) {
                let source_part = parts
                    .iter()
                    .find(|part| {
                        part.file_id == segment.file_id
                            && part.part_index == segment.source_part_index
                    })
                    .ok_or(AppError::Storage(unifs_storage::Error::InvalidLayout))?;
                let bytes = read_source_part(source.as_ref(), source_part).await?;
                verified = Some((key, bytes));
            }
            let source_bytes = verified
                .as_ref()
                .map(|(_, bytes)| bytes.as_slice())
                .ok_or(AppError::Storage(unifs_storage::Error::InvalidLayout))?;
            let name = object_name(operation, u32::try_from(index).unwrap_or(u32::MAX))?;
            let object = ObjectName::from_bytes(name.to_lower_hex().as_bytes())
                .map_err(AppError::Provider)?;
            let part = copy_segment(
                destination.as_ref(),
                source_bytes,
                segment,
                &object,
                name,
                state.config.transport_piece_size(),
                cancel,
            )
            .await?;
            copied.push(part);
        }
        if cancel.is_cancelled() {
            return Err(AppError::OperationCancelled);
        }
        Ok(())
    }
    .await;
    if let Err(error) = result {
        for part in &copied {
            if let Ok(provider) = state.provider(part.account_id) {
                let _ = provider.delete_object(&part.provider_object_id).await;
            }
        }
        let at = now(state)?;
        let mut rolled = journal.clone();
        let _ = rolled.apply(RelocationEvent::Rollback, at);
        {
            let db_holder = std::sync::Mutex::new(&mut state.db);
            let storage = DbStoragePorts::new(&db_holder, Arc::clone(&state.clock));
            for destination in reservations.keys() {
                let _ = unifs_storage::ReservationStore::release(&storage, &operation, destination);
            }
            let _ = storage.save(&unifs_storage::JournalRecord::Relocation(rolled));
        }
        return Err(error);
    }
    let mut by_file: BTreeMap<NodeId, Vec<PartRecord>> = BTreeMap::new();
    for part in &copied {
        by_file.entry(part.file_id).or_default().push(part.clone());
    }
    let mut operations = Vec::new();
    for (file_id, migrated) in &by_file {
        let kept: Vec<PartRecord> = state
            .db
            .parts(*file_id)?
            .into_iter()
            .filter(|part| part.account_id != account_id)
            .collect();
        let parts = merge_parts(&kept, migrated)?;
        operations.push(VaultOp::PartsSet { file_id: *file_id, parts });
    }
    let at = now(state)?;
    let mut verified = journal.clone();
    let _ = verified.apply(RelocationEvent::Reserve, at);
    let _ = verified.apply(RelocationEvent::Copied, at);
    let _ = verified.apply(RelocationEvent::Verified, at);
    {
        let db_holder = std::sync::Mutex::new(&mut state.db);
        let storage = DbStoragePorts::new(&db_holder, Arc::clone(&state.clock));
        storage.save(&unifs_storage::JournalRecord::Relocation(verified.clone()))?;
    }
    commit_ops(state, operations).await?;
    crate::commit::after_commit(state).await;
    let mut committed = verified;
    let _ = committed.apply(RelocationEvent::Committed, at);
    {
        let db_holder = std::sync::Mutex::new(&mut state.db);
        let storage = DbStoragePorts::new(&db_holder, Arc::clone(&state.clock));
        storage.save(&unifs_storage::JournalRecord::Relocation(committed.clone()))?;
    }
    for part in &parts {
        if let Ok(provider) = state.provider(account_id) {
            if let Err(error) = provider.delete_object(&part.provider_object_id).await {
                tracing::warn!(code = %error.code(), "the old migrated part could not be deleted");
            }
        }
    }
    let at = now(state)?;
    {
        let db_holder = std::sync::Mutex::new(&mut state.db);
        let storage = DbStoragePorts::new(&db_holder, Arc::clone(&state.clock));
        for destination in reservations.keys() {
            let _ = unifs_storage::ReservationStore::release(&storage, &operation, destination);
        }
        storage.save(&unifs_storage::JournalRecord::Relocation({
            let mut finished = committed;
            let _ = finished.apply(RelocationEvent::OldPartsDeleted, at);
            let _ = finished.apply(RelocationEvent::Finish, at);
            finished
        }))?;
    }
    crate::accounts::finish_removal(state, account_id).await
}

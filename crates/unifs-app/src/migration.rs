use std::collections::BTreeMap;
use std::sync::Arc;

use unifs_provider_api::{CancelFlag, MimeType, ObjectName, ProviderObjectId, StorageProvider};
use unifs_storage::{
    plan_migration, HasherFactory, JournalStore, MigrationPart, MigrationSegment, RelocationEvent,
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

struct SegmentUpload<'a> {
    segment: &'a MigrationSegment,
    session: Box<dyn unifs_provider_api::UploadSession>,
    piece: u64,
    buffer: Vec<u8>,
    sent: u64,
    md5: unifs_storage::Md5Hasher,
    app: Box<dyn unifs_storage::StoredHasher>,
    cancel: &'a CancelFlag,
    cloud_name: CloudObjectName,
}

impl<'a> SegmentUpload<'a> {
    async fn begin(
        destination: &dyn StorageProvider,
        segment: &'a MigrationSegment,
        name: ObjectName,
        cloud_name: CloudObjectName,
        piece_size: u32,
        cancel: &'a CancelFlag,
    ) -> Result<Self, AppError> {
        let location = destination.ensure_location(unifs_provider_api::LocationKind::Data).await?;
        let capabilities = destination.capabilities()?;
        let mime = MimeType::from_bytes(b"application/octet-stream").map_err(AppError::Provider)?;
        let session =
            destination.begin_upload(&location, &name, segment.byte_length, &mime).await?;
        let alignment = capabilities.piece_alignment.max(1);
        let piece = (u64::from(piece_size) / alignment).max(1) * alignment;
        Ok(Self {
            segment,
            session,
            piece,
            buffer: Vec::new(),
            sent: 0,
            md5: unifs_storage::Md5Hasher::new(),
            app: unifs_storage::Blake3HasherFactory.hasher(),
            cancel,
            cloud_name,
        })
    }

    async fn push(&mut self, bytes: &[u8]) -> Result<(), AppError> {
        self.md5.update(bytes);
        self.app.update(bytes);
        self.buffer.extend_from_slice(bytes);
        while u64::try_from(self.buffer.len()).unwrap_or(u64::MAX) >= self.piece {
            let length = usize::try_from(self.piece)
                .map_err(|_| AppError::Storage(unifs_storage::Error::InvalidLayout))?;
            self.send(length).await?;
        }
        Ok(())
    }

    async fn send(&mut self, length: usize) -> Result<(), AppError> {
        if self.cancel.is_cancelled() {
            return Err(AppError::OperationCancelled);
        }
        let piece = self
            .buffer
            .get(..length)
            .ok_or(AppError::Storage(unifs_storage::Error::InvalidLayout))?;
        let confirmed = self.session.send_piece(self.sent, piece, self.cancel).await?;
        let expected = self
            .sent
            .checked_add(u64::try_from(length).unwrap_or(u64::MAX))
            .ok_or(AppError::Storage(unifs_storage::Error::InvalidLayout))?;
        if confirmed != expected {
            return Err(AppError::Storage(unifs_storage::Error::OffsetMismatch {
                expected,
                actual: confirmed,
            }));
        }
        self.sent = confirmed;
        self.buffer.drain(..length);
        Ok(())
    }

    async fn finish(mut self) -> Result<PartRecord, AppError> {
        let pending = self.buffer.len();
        if pending > 0 {
            self.send(pending).await?;
        }
        if self.sent != self.segment.byte_length {
            return Err(AppError::Storage(unifs_storage::Error::DownloadShort {
                expected: self.segment.byte_length,
                actual: self.sent,
            }));
        }
        let info = self.session.finish().await?;
        if info.size != self.segment.byte_length {
            return Err(AppError::Storage(unifs_storage::Error::ProviderSizeMismatch {
                expected: self.segment.byte_length,
                actual: info.size,
            }));
        }
        let expected_md5 = self.md5.finish();
        if let Some(checksum) = &info.checksum {
            if checksum != &expected_md5 {
                return Err(AppError::Storage(unifs_storage::Error::ChecksumMismatch));
            }
        }
        let provider_object_id =
            ProviderObjectId::parse_bytes(&info.provider_object_id).map_err(AppError::Types)?;
        let app_hash = self.app.finish();
        Ok(PartRecord {
            file_id: self.segment.file_id,
            part_index: PartIndex(0),
            byte_offset: self.segment.byte_offset,
            byte_length: self.segment.byte_length,
            account_id: self.segment.account_id,
            provider_object_id,
            cloud_object_name: self.cloud_name,
            provider_hash: info.checksum,
            app_hash: Some(app_hash),
            provider_modified_at: info.modified_at,
            status: PartStatus::Verified,
        })
    }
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
        let mut segment_cursor = 0usize;
        for part in &parts {
            if cancel.is_cancelled() {
                return Err(AppError::OperationCancelled);
            }
            let source = state.provider(account_id)?;
            let info = source.stat(&part.provider_object_id).await?;
            unifs_storage::verify_part_metadata(part, &info)?;
            let mut body = source.open_download(&part.provider_object_id, None).await?;
            let mut part_hasher = unifs_storage::Blake3HasherFactory.hasher();
            let mut received = 0u64;
            let mut active: Option<SegmentUpload<'_>> = None;
            loop {
                if cancel.is_cancelled() {
                    return Err(AppError::OperationCancelled);
                }
                let chunk =
                    body.read_chunk(u64::from(state.config.transport_piece_size()), cancel).await?;
                if chunk.is_empty() {
                    break;
                }
                part_hasher.update(&chunk);
                received = received
                    .checked_add(u64::try_from(chunk.len()).unwrap_or(u64::MAX))
                    .ok_or(AppError::Storage(unifs_storage::Error::InvalidLayout))?;
                if received > part.byte_length {
                    return Err(AppError::Storage(unifs_storage::Error::DownloadShort {
                        expected: part.byte_length,
                        actual: received,
                    }));
                }
                let mut offset = 0usize;
                while offset < chunk.len() {
                    if active.is_none() {
                        let segment = plan
                            .segments
                            .get(segment_cursor)
                            .ok_or(AppError::Storage(unifs_storage::Error::InvalidLayout))?;
                        if segment.file_id != part.file_id
                            || segment.source_part_index != part.part_index
                        {
                            return Err(AppError::Storage(unifs_storage::Error::InvalidLayout));
                        }
                        let name = object_name(
                            operation,
                            u32::try_from(segment_cursor).unwrap_or(u32::MAX),
                        )?;
                        let object = ObjectName::from_bytes(name.to_lower_hex().as_bytes())
                            .map_err(AppError::Provider)?;
                        let destination = state.provider(segment.account_id)?;
                        active = Some(
                            SegmentUpload::begin(
                                destination.as_ref(),
                                segment,
                                object,
                                name,
                                state.config.transport_piece_size(),
                                cancel,
                            )
                            .await?,
                        );
                    }
                    let segment = active
                        .as_ref()
                        .ok_or(AppError::Storage(unifs_storage::Error::InvalidLayout))?;
                    let consumed = segment
                        .sent
                        .checked_add(u64::try_from(segment.buffer.len()).unwrap_or(u64::MAX))
                        .ok_or(AppError::Storage(unifs_storage::Error::InvalidLayout))?;
                    let needed = segment.segment.byte_length.saturating_sub(consumed);
                    if needed == 0 {
                        let finished = active
                            .take()
                            .ok_or(AppError::Storage(unifs_storage::Error::InvalidLayout))?;
                        copied.push(finished.finish().await?);
                        segment_cursor += 1;
                        continue;
                    }
                    let take =
                        usize::try_from(needed).unwrap_or(usize::MAX).min(chunk.len() - offset);
                    let slice = chunk
                        .get(offset..offset + take)
                        .ok_or(AppError::Storage(unifs_storage::Error::InvalidLayout))?;
                    active
                        .as_mut()
                        .ok_or(AppError::Storage(unifs_storage::Error::InvalidLayout))?
                        .push(slice)
                        .await?;
                    offset += take;
                }
            }
            if let Some(finished) = active.take() {
                let consumed = finished
                    .sent
                    .checked_add(u64::try_from(finished.buffer.len()).unwrap_or(u64::MAX))
                    .ok_or(AppError::Storage(unifs_storage::Error::InvalidLayout))?;
                if consumed != finished.segment.byte_length {
                    return Err(AppError::Storage(unifs_storage::Error::DownloadShort {
                        expected: part.byte_length,
                        actual: received,
                    }));
                }
                copied.push(finished.finish().await?);
                segment_cursor += 1;
            }
            if received != part.byte_length {
                return Err(AppError::Storage(unifs_storage::Error::DownloadShort {
                    expected: part.byte_length,
                    actual: received,
                }));
            }
            if let Some(recorded) = &part.app_hash {
                let computed = part_hasher.finish();
                if &computed != recorded {
                    return Err(AppError::Storage(unifs_storage::Error::AppHashMismatch));
                }
            }
        }
        if segment_cursor != plan.segments.len() {
            return Err(AppError::Storage(unifs_storage::Error::InvalidLayout));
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

use std::collections::BTreeMap;
use std::sync::Arc;

use provider_api::{CancelFlag, ObjectName, StorageProvider};
use storage::{
    plan_migration, HasherFactory, JournalStore, MigrationPart, RelocationEvent, RelocationJournal,
    RelocationKind, Reservation, ReservationStore,
};
use types::{AccountId, NodeId, PartRecord, RequestId, VaultOp};

use crate::commit::{commit_ops, now};
use crate::error::AppError;
use crate::state::CoreState;
use crate::storage_adapters::{account_spaces, DbStoragePorts};

mod naming;
mod segment_upload;

pub(crate) use naming::object_name;
use naming::{merge_parts, transaction};
use segment_upload::SegmentUpload;

pub(crate) async fn remove_secondary(
    state: &mut CoreState,
    request_id: RequestId,
    account_id: AccountId,
    cancel: &CancelFlag,
) -> Result<protocol::CommandResult, AppError> {
    state.session_state()?;
    if state
        .db
        .journal_entries(Some(db::JournalKind::Migration))?
        .iter()
        .any(|entry| entry.state == db::JournalState::Pending)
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
            storage.save(&storage::JournalRecord::Relocation(journal.clone()))?;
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
            storage::verify_part_metadata(part, &info)?;
            let mut body = source.open_download(&part.provider_object_id, None).await?;
            let mut part_hasher = storage::Blake3HasherFactory.hasher();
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
                    .ok_or(AppError::Storage(storage::Error::InvalidLayout))?;
                if received > part.byte_length {
                    return Err(AppError::Storage(storage::Error::DownloadShort {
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
                            .ok_or(AppError::Storage(storage::Error::InvalidLayout))?;
                        if segment.file_id != part.file_id
                            || segment.source_part_index != part.part_index
                        {
                            return Err(AppError::Storage(storage::Error::InvalidLayout));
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
                    let segment =
                        active.as_ref().ok_or(AppError::Storage(storage::Error::InvalidLayout))?;
                    let consumed = segment
                        .sent
                        .checked_add(u64::try_from(segment.buffer.len()).unwrap_or(u64::MAX))
                        .ok_or(AppError::Storage(storage::Error::InvalidLayout))?;
                    let needed = segment.segment.byte_length.saturating_sub(consumed);
                    if needed == 0 {
                        let finished = active
                            .take()
                            .ok_or(AppError::Storage(storage::Error::InvalidLayout))?;
                        copied.push(finished.finish().await?);
                        segment_cursor += 1;
                        continue;
                    }
                    let take =
                        usize::try_from(needed).unwrap_or(usize::MAX).min(chunk.len() - offset);
                    let slice = chunk
                        .get(offset..offset + take)
                        .ok_or(AppError::Storage(storage::Error::InvalidLayout))?;
                    active
                        .as_mut()
                        .ok_or(AppError::Storage(storage::Error::InvalidLayout))?
                        .push(slice)
                        .await?;
                    offset += take;
                }
            }
            if let Some(finished) = active.take() {
                let consumed = finished
                    .sent
                    .checked_add(u64::try_from(finished.buffer.len()).unwrap_or(u64::MAX))
                    .ok_or(AppError::Storage(storage::Error::InvalidLayout))?;
                if consumed != finished.segment.byte_length {
                    return Err(AppError::Storage(storage::Error::DownloadShort {
                        expected: part.byte_length,
                        actual: received,
                    }));
                }
                copied.push(finished.finish().await?);
                segment_cursor += 1;
            }
            if received != part.byte_length {
                return Err(AppError::Storage(storage::Error::DownloadShort {
                    expected: part.byte_length,
                    actual: received,
                }));
            }
            if let Some(recorded) = &part.app_hash {
                let computed = part_hasher.finish();
                if &computed != recorded {
                    return Err(AppError::Storage(storage::Error::AppHashMismatch));
                }
            }
        }
        if segment_cursor != plan.segments.len() {
            return Err(AppError::Storage(storage::Error::InvalidLayout));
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
                let _ = storage::ReservationStore::release(&storage, &operation, destination);
            }
            let _ = storage.save(&storage::JournalRecord::Relocation(rolled));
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
        storage.save(&storage::JournalRecord::Relocation(verified.clone()))?;
    }
    commit_ops(state, operations).await?;
    crate::commit::after_commit(state).await;
    let mut committed = verified;
    let _ = committed.apply(RelocationEvent::Committed, at);
    {
        let db_holder = std::sync::Mutex::new(&mut state.db);
        let storage = DbStoragePorts::new(&db_holder, Arc::clone(&state.clock));
        storage.save(&storage::JournalRecord::Relocation(committed.clone()))?;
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
            let _ = storage::ReservationStore::release(&storage, &operation, destination);
        }
        storage.save(&storage::JournalRecord::Relocation({
            let mut finished = committed;
            let _ = finished.apply(RelocationEvent::OldPartsDeleted, at);
            let _ = finished.apply(RelocationEvent::Finish, at);
            finished
        }))?;
    }
    crate::accounts::finish_removal(state, account_id).await
}

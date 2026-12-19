use std::collections::BTreeMap;
use std::sync::Arc;

use provider_api::{CancelFlag, ObjectName, StorageProvider};
use storage::{
    plan_migration, HasherFactory, JournalStore, MigrationPart, RelocationEvent, RelocationJournal,
    RelocationKind, Reservation, ReservationStore,
};
use support::Clock;
use tokio::sync::Mutex;
use types::{AccountId, NodeId, PartRecord, RequestId, Timestamp, VaultOp};

use crate::commit::{commit_ops_tracked, now};
use crate::error::AppError;
use crate::state::CoreState;
use crate::storage_adapters::{account_spaces, DbStoragePorts};

mod naming;
mod segment_upload;

pub(crate) use naming::object_name;
use naming::{merge_parts, transaction};
use segment_upload::SegmentUpload;

pub(crate) struct MigrationStart {
    account_id: AccountId,
    source_provider: Arc<dyn StorageProvider>,
    parts: Vec<PartRecord>,
    providers: Vec<(AccountId, Arc<dyn StorageProvider>)>,
    config: support::AppConfig,
    db: db::Database,
    clock: Arc<dyn Clock>,
    cancel: CancelFlag,
    operation: storage::OperationId,
    started: Timestamp,
}

impl MigrationStart {
    fn provider(&self, account_id: AccountId) -> Result<Arc<dyn StorageProvider>, AppError> {
        if account_id == self.account_id {
            return Ok(Arc::clone(&self.source_provider));
        }
        self.providers
            .iter()
            .find(|(id, _)| *id == account_id)
            .map(|(_, provider)| Arc::clone(provider))
            .ok_or(AppError::AccountNotFound)
    }
}

pub(crate) struct MigrationCopied {
    journal: RelocationJournal,
    operation: storage::OperationId,
    reservations: BTreeMap<AccountId, u64>,
    copied: Vec<PartRecord>,
}

pub(crate) struct MigrationCleanup {
    parts: Vec<PartRecord>,
    source_provider: Arc<dyn StorageProvider>,
    operation: storage::OperationId,
    reservations: BTreeMap<AccountId, u64>,
    journal: RelocationJournal,
    db: db::Database,
    clock: Arc<dyn Clock>,
}

async fn prepare_migration(
    state: &mut CoreState,
    request_id: RequestId,
    account_id: AccountId,
    cancel: CancelFlag,
) -> Result<Option<MigrationStart>, AppError> {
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
        return Ok(None);
    }
    let providers: Vec<(AccountId, Arc<dyn StorageProvider>)> = state
        .accounts
        .iter()
        .filter(|(id, runtime)| **id != account_id && runtime.provider.is_some())
        .filter_map(|(id, runtime)| {
            runtime.provider.as_ref().map(|provider| (*id, Arc::clone(provider)))
        })
        .collect();
    let first_part = parts.first().ok_or(AppError::NodeNotFound)?;
    let operation = transaction(request_id, first_part.file_id);
    let started = now(state)?;
    let source_provider = state.provider(account_id)?;
    Ok(Some(MigrationStart {
        account_id,
        source_provider,
        parts,
        providers,
        config: state.config.clone(),
        db: state.db.clone(),
        clock: Arc::clone(&state.clock),
        cancel,
        operation,
        started,
    }))
}

async fn copy_segments(
    start: &MigrationStart,
    plan: &storage::MigrationPlan,
    copied: &mut Vec<PartRecord>,
) -> Result<(), AppError> {
    let operation = start.operation;
    let cancel = &start.cancel;
    let mut segment_cursor = 0usize;
    for part in &start.parts {
        if cancel.is_cancelled() {
            return Err(AppError::OperationCancelled);
        }
        let source = start.provider(start.account_id)?;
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
                body.read_chunk(u64::from(start.config.transport_piece_size()), cancel).await?;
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
                    let name =
                        object_name(operation, u32::try_from(segment_cursor).unwrap_or(u32::MAX))?;
                    let object = ObjectName::from_bytes(name.to_lower_hex().as_bytes())
                        .map_err(AppError::Provider)?;
                    let destination = start.provider(segment.account_id)?;
                    active = Some(
                        SegmentUpload::begin(
                            destination.as_ref(),
                            segment,
                            object,
                            name,
                            start.config.transport_piece_size(),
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
                    let finished =
                        active.take().ok_or(AppError::Storage(storage::Error::InvalidLayout))?;
                    copied.push(finished.finish().await?);
                    segment_cursor += 1;
                    continue;
                }
                let take = usize::try_from(needed).unwrap_or(usize::MAX).min(chunk.len() - offset);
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

async fn migration_copy(start: &MigrationStart) -> Result<Option<MigrationCopied>, AppError> {
    let spaces = account_spaces(&start.db, &start.config, &start.providers).await?;
    let migration_parts: Vec<MigrationPart> = start
        .parts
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
        return Ok(None);
    }
    let journal = RelocationJournal::start(
        start.operation,
        RelocationKind::Migration,
        plan.segments.clone(),
        start.started,
    );
    let reservations = {
        let mut totals: BTreeMap<AccountId, u64> = BTreeMap::new();
        for segment in &plan.segments {
            *totals.entry(segment.account_id).or_insert(0) += segment.byte_length;
        }
        totals
    };
    {
        let storage = DbStoragePorts::new(start.db.clone(), Arc::clone(&start.clock));
        storage.save(&storage::JournalRecord::Relocation(journal.clone()))?;
        for (destination, bytes) in &reservations {
            storage.set(&Reservation {
                transaction_id: start.operation,
                account_id: *destination,
                bytes: *bytes,
            })?;
        }
    }
    let mut copied = Vec::new();
    if let Err(error) = copy_segments(start, &plan, &mut copied).await {
        rollback_copy(start, &journal, &reservations, &copied).await;
        return Err(error);
    }
    Ok(Some(MigrationCopied { journal, operation: start.operation, reservations, copied }))
}

async fn rollback_copy(
    start: &MigrationStart,
    journal: &RelocationJournal,
    reservations: &BTreeMap<AccountId, u64>,
    copied: &[PartRecord],
) {
    let referenced: Option<std::collections::HashSet<_>> = match start.db.projection() {
        Ok(projection) => {
            Some(projection.parts.into_iter().map(|part| part.provider_object_id).collect())
        }
        Err(error) => {
            tracing::warn!(
                code = error.code(),
                "the migration rollback skipped part deletion without a projection"
            );
            None
        }
    };
    if let Some(referenced) = &referenced {
        for part in copied {
            if referenced.contains(&part.provider_object_id) {
                continue;
            }
            if let Ok(provider) = start.provider(part.account_id) {
                let _ = provider.delete_object(&part.provider_object_id).await;
            }
        }
    }
    let at = start.clock.now().unwrap_or(journal.updated_at);
    let mut rolled = journal.clone();
    let _ = rolled.apply(RelocationEvent::Rollback, at);
    let storage = DbStoragePorts::new(start.db.clone(), Arc::clone(&start.clock));
    for destination in reservations.keys() {
        if let Err(error) =
            storage::ReservationStore::release(&storage, &start.operation, destination)
        {
            tracing::warn!(code = %error.code(), "a migration reservation could not be released");
        }
    }
    if let Err(error) = storage.save(&storage::JournalRecord::Relocation(rolled)) {
        tracing::warn!(code = %error.code(), "the rolled-back migration journal could not be saved");
    }
}

fn same_parts(left: &[PartRecord], right: &[PartRecord]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let ids: std::collections::HashSet<_> =
        right.iter().map(|part| &part.provider_object_id).collect();
    left.iter().all(|part| ids.contains(&part.provider_object_id))
}

async fn resolve_commit(
    state: &mut CoreState,
    operation: storage::OperationId,
    journal: &RelocationJournal,
    intended: Option<vault::ChangeRecordName>,
) -> Result<bool, AppError> {
    if crate::recovery::relocation_committed(state, operation, journal)? {
        return Ok(true);
    }
    let Some(name) = intended else {
        return Ok(false);
    };
    match crate::recovery::resolve_commit_record(state, &name.to_string()).await? {
        crate::recovery::UploadCommitOutcome::Committed => Ok(true),
        crate::recovery::UploadCommitOutcome::Absent => Ok(false),
    }
}

async fn migration_commit(
    state: &mut CoreState,
    start: &MigrationStart,
    copied: &MigrationCopied,
) -> Result<Option<MigrationCleanup>, AppError> {
    let operation = copied.operation;
    let source_parts: Vec<PartRecord> = state
        .db
        .projection()?
        .parts
        .into_iter()
        .filter(|part| part.account_id == start.account_id)
        .collect();
    if !same_parts(&source_parts, &start.parts) {
        return Ok(None);
    }
    let mut by_file: BTreeMap<NodeId, Vec<PartRecord>> = BTreeMap::new();
    for part in &copied.copied {
        by_file.entry(part.file_id).or_default().push(part.clone());
    }
    let mut operations = Vec::new();
    for (file_id, migrated) in &by_file {
        let kept: Vec<PartRecord> = state
            .db
            .parts(*file_id)?
            .into_iter()
            .filter(|part| part.account_id != start.account_id)
            .collect();
        let parts = merge_parts(&kept, migrated)?;
        operations.push(VaultOp::PartsSet { file_id: *file_id, parts });
    }
    let at = now(state)?;
    let mut verified = copied.journal.clone();
    let _ = verified.apply(RelocationEvent::Reserve, at);
    let _ = verified.apply(RelocationEvent::Copied, at);
    let _ = verified.apply(RelocationEvent::Verified, at);
    {
        let storage = DbStoragePorts::new(state.db.clone(), Arc::clone(&state.clock));
        storage.save(&storage::JournalRecord::Relocation(verified.clone()))?;
    }
    let mut intended = None;
    if let Err(error) = commit_ops_tracked(state, operations, &mut intended).await {
        if !resolve_commit(state, copied.operation, &verified, intended).await? {
            rollback_copy(start, &verified, &copied.reservations, &copied.copied).await;
            return Err(error);
        }
    }
    crate::commit::after_commit(state).await;
    let mut committed = verified;
    let _ = committed.apply(RelocationEvent::Committed, at);
    {
        let storage = DbStoragePorts::new(state.db.clone(), Arc::clone(&state.clock));
        storage.save(&storage::JournalRecord::Relocation(committed.clone()))?;
    }
    Ok(Some(MigrationCleanup {
        parts: start.parts.clone(),
        source_provider: Arc::clone(&start.source_provider),
        operation,
        reservations: copied.reservations.clone(),
        journal: committed,
        db: state.db.clone(),
        clock: Arc::clone(&state.clock),
    }))
}

async fn migration_cleanup(cleanup: MigrationCleanup) {
    for part in &cleanup.parts {
        if let Err(error) = cleanup.source_provider.delete_object(&part.provider_object_id).await {
            tracing::warn!(code = %error.code(), "the old migrated part could not be deleted");
        }
    }
    let at = cleanup.clock.now().unwrap_or(cleanup.journal.updated_at);
    let storage = DbStoragePorts::new(cleanup.db, Arc::clone(&cleanup.clock));
    for destination in cleanup.reservations.keys() {
        let _ = storage::ReservationStore::release(&storage, &cleanup.operation, destination);
    }
    let mut finished = cleanup.journal;
    let _ = finished.apply(RelocationEvent::OldPartsDeleted, at);
    let _ = finished.apply(RelocationEvent::Finish, at);
    let _ = storage.save(&storage::JournalRecord::Relocation(finished));
}

pub(crate) async fn remove_secondary(
    state: &Arc<Mutex<CoreState>>,
    request_id: RequestId,
    account_id: AccountId,
    cancel: CancelFlag,
) -> Result<protocol::CommandResult, AppError> {
    let start = {
        let mut guard = state.lock().await;
        match prepare_migration(&mut guard, request_id, account_id, cancel).await? {
            Some(start) => {
                guard.migration_in_progress = true;
                start
            }
            None => return crate::accounts::finish_removal(&mut guard, account_id).await,
        }
    };
    let copied = match migration_copy(&start).await {
        Ok(Some(copied)) => copied,
        Ok(None) => {
            let mut guard = state.lock().await;
            guard.migration_in_progress = false;
            return crate::accounts::finish_removal(&mut guard, account_id).await;
        }
        Err(error) => {
            let mut guard = state.lock().await;
            guard.migration_in_progress = false;
            return Err(error);
        }
    };
    let commit = {
        let mut guard = state.lock().await;
        migration_commit(&mut guard, &start, &copied).await
    };
    let cleanup = match commit {
        Ok(Some(cleanup)) => cleanup,
        Ok(None) => {
            {
                let mut guard = state.lock().await;
                guard.migration_in_progress = false;
            }
            rollback_copy(&start, &copied.journal, &copied.reservations, &copied.copied).await;
            return Err(AppError::OperationInProgress);
        }
        Err(error) => {
            let mut guard = state.lock().await;
            guard.migration_in_progress = false;
            return Err(error);
        }
    };
    migration_cleanup(cleanup).await;
    let mut guard = state.lock().await;
    guard.migration_in_progress = false;
    crate::accounts::finish_removal(&mut guard, account_id).await
}

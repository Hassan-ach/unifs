#[cfg(test)]
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use db::{Database, JournalKind, JournalState};
use provider_api::StorageProvider;
use storage::{
    AccountCapacity, AccountSpace, CommitSink, CommittedPart, JournalRecord, JournalStore,
    PartRecord, Reservation, ReservationStore, RetryControl, StorageChange,
};
use support::Clock;
use types::{AccountId, AccountStatus, FileId, PartIndex};

use crate::error::AppError;
use crate::journal_codec;
use crate::state::CoreState;

#[cfg(test)]
pub(crate) struct MemoryJournalStore {
    inner: Mutex<BTreeMap<String, JournalRecord>>,
}

#[cfg(test)]
impl MemoryJournalStore {
    pub(crate) fn new() -> Self {
        Self { inner: Mutex::new(BTreeMap::new()) }
    }
}

#[cfg(test)]
impl JournalStore for MemoryJournalStore {
    fn save(&self, record: &JournalRecord) -> Result<(), storage::Error> {
        let key = record.operation_id().to_hex();
        self.inner.lock().map_err(|_| storage::Error::JournalStore)?.insert(key, record.clone());
        Ok(())
    }

    fn load(
        &self,
        operation_id: &storage::OperationId,
    ) -> Result<Option<JournalRecord>, storage::Error> {
        Ok(self
            .inner
            .lock()
            .map_err(|_| storage::Error::JournalStore)?
            .get(&operation_id.to_hex())
            .cloned())
    }

    fn remove(&self, operation_id: &storage::OperationId) -> Result<(), storage::Error> {
        self.inner.lock().map_err(|_| storage::Error::JournalStore)?.remove(&operation_id.to_hex());
        Ok(())
    }

    fn list(&self) -> Result<Vec<JournalRecord>, storage::Error> {
        Ok(self.inner.lock().map_err(|_| storage::Error::JournalStore)?.values().cloned().collect())
    }
}

#[cfg(test)]
pub(crate) struct MemoryReservations {
    inner: Mutex<Vec<Reservation>>,
}

#[cfg(test)]
impl MemoryReservations {
    pub(crate) fn new() -> Self {
        Self { inner: Mutex::new(Vec::new()) }
    }
}

#[cfg(test)]
impl ReservationStore for MemoryReservations {
    fn set(&self, reservation: &Reservation) -> Result<(), storage::Error> {
        let mut inner = self.inner.lock().map_err(|_| storage::Error::ReservationStore)?;
        inner.retain(|existing| {
            !(existing.transaction_id == reservation.transaction_id
                && existing.account_id == reservation.account_id)
        });
        inner.push(reservation.clone());
        Ok(())
    }

    fn release(
        &self,
        transaction_id: &storage::OperationId,
        account_id: &AccountId,
    ) -> Result<(), storage::Error> {
        let mut inner = self.inner.lock().map_err(|_| storage::Error::ReservationStore)?;
        inner.retain(|existing| {
            !(existing.transaction_id == *transaction_id && existing.account_id == *account_id)
        });
        Ok(())
    }

    fn release_transaction(
        &self,
        transaction_id: &storage::OperationId,
    ) -> Result<(), storage::Error> {
        let mut inner = self.inner.lock().map_err(|_| storage::Error::ReservationStore)?;
        inner.retain(|existing| existing.transaction_id != *transaction_id);
        Ok(())
    }

    fn list(&self) -> Result<Vec<Reservation>, storage::Error> {
        Ok(self.inner.lock().map_err(|_| storage::Error::ReservationStore)?.clone())
    }
}

fn request_from_operation(operation: &storage::OperationId) -> types::RequestId {
    types::RequestId::from_uuid(uuid::Uuid::from_bytes(*operation.as_bytes()))
}

fn operation_from_request(request: types::RequestId) -> storage::OperationId {
    storage::OperationId::from_bytes(request.wire_bytes())
}

fn journal_kind(kind: storage::OperationKind) -> Option<JournalKind> {
    match kind {
        storage::OperationKind::Upload => Some(JournalKind::Upload),
        storage::OperationKind::Download => None,
        storage::OperationKind::Delete => Some(JournalKind::Delete),
        storage::OperationKind::Migration | storage::OperationKind::Consolidation => {
            Some(JournalKind::Migration)
        }
    }
}

fn storage_kind(kind: JournalKind) -> bool {
    matches!(kind, JournalKind::Upload | JournalKind::Delete | JournalKind::Migration)
}

pub(crate) struct DbStoragePorts<'a, 'b> {
    db: &'a Mutex<&'b mut Database>,
    clock: Arc<dyn Clock>,
}

impl<'a, 'b> DbStoragePorts<'a, 'b> {
    pub(crate) fn new(db: &'a Mutex<&'b mut Database>, clock: Arc<dyn Clock>) -> Self {
        Self { db, clock }
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, &'b mut Database>, storage::Error> {
        self.db.lock().map_err(|_| storage::Error::JournalStore)
    }
}

impl JournalStore for DbStoragePorts<'_, '_> {
    fn save(&self, record: &JournalRecord) -> Result<(), storage::Error> {
        let Some(kind) = journal_kind(record.kind()) else {
            return Ok(());
        };
        let operation = request_from_operation(record.operation_id());
        let now = self.clock.now().map_err(|_| storage::Error::JournalStore)?;
        let payload = journal_codec::encode(record).map_err(|_| storage::Error::JournalStore)?;
        let terminal = journal_codec::journal_is_terminal(record);
        let mut db = self.lock()?;
        match db.journal_entry(operation) {
            Ok(Some(entry)) => {
                if entry.state == JournalState::Pending {
                    let at =
                        if now.unix_ms < entry.updated_at.unix_ms { entry.updated_at } else { now };
                    db.update_journal_payload(operation, &payload, at)
                        .map_err(|_| storage::Error::JournalStore)?;
                    if terminal {
                        db.mark_journal_applied(operation, at)
                            .map_err(|_| storage::Error::JournalStore)?;
                        if matches!(
                            record,
                            JournalRecord::Upload(journal)
                                if journal.state == storage::UploadState::Complete
                        ) {
                            let _ = db.remove_journal_entry(operation);
                        }
                    }
                }
            }
            Ok(None) => {
                db.append_journal(operation, kind, &payload, now)
                    .map_err(|_| storage::Error::JournalStore)?;
                if terminal {
                    db.mark_journal_applied(operation, now)
                        .map_err(|_| storage::Error::JournalStore)?;
                    if matches!(
                        record,
                        JournalRecord::Upload(journal)
                            if journal.state == storage::UploadState::Complete
                    ) {
                        let _ = db.remove_journal_entry(operation);
                    }
                }
            }
            Err(_) => return Err(storage::Error::JournalStore),
        }
        Ok(())
    }

    fn load(
        &self,
        operation_id: &storage::OperationId,
    ) -> Result<Option<JournalRecord>, storage::Error> {
        let operation = request_from_operation(operation_id);
        let db = self.lock()?;
        let entry = db.journal_entry(operation).map_err(|_| storage::Error::JournalStore)?;
        match entry {
            Some(entry) if storage_kind(entry.kind) => journal_codec::decode(&entry.payload)
                .map(Some)
                .map_err(|_| storage::Error::JournalStore),
            Some(_) => Ok(None),
            None => Ok(None),
        }
    }

    fn remove(&self, operation_id: &storage::OperationId) -> Result<(), storage::Error> {
        let operation = request_from_operation(operation_id);
        let mut db = self.lock()?;
        db.remove_journal_entry(operation).map_err(|_| storage::Error::JournalStore)
    }

    fn list(&self) -> Result<Vec<JournalRecord>, storage::Error> {
        let db = self.lock()?;
        let entries = db.journal_entries(None).map_err(|_| storage::Error::JournalStore)?;
        let mut records = Vec::new();
        for entry in entries {
            if storage_kind(entry.kind) {
                records.push(
                    journal_codec::decode(&entry.payload)
                        .map_err(|_| storage::Error::JournalStore)?,
                );
            }
        }
        Ok(records)
    }
}

impl ReservationStore for DbStoragePorts<'_, '_> {
    fn set(&self, reservation: &Reservation) -> Result<(), storage::Error> {
        let transaction = request_from_operation(&reservation.transaction_id);
        let mut db = self.lock()?;
        db.reserve(transaction, reservation.account_id, reservation.bytes)
            .map_err(|_| storage::Error::ReservationStore)
    }

    fn release(
        &self,
        transaction_id: &storage::OperationId,
        account_id: &AccountId,
    ) -> Result<(), storage::Error> {
        let transaction = request_from_operation(transaction_id);
        let mut db = self.lock()?;
        db.release_reservation(transaction, *account_id)
            .map(|_| ())
            .map_err(|_| storage::Error::ReservationStore)
    }

    fn release_transaction(
        &self,
        transaction_id: &storage::OperationId,
    ) -> Result<(), storage::Error> {
        let transaction = request_from_operation(transaction_id);
        let mut db = self.lock()?;
        db.release_transaction(transaction)
            .map(|_| ())
            .map_err(|_| storage::Error::ReservationStore)
    }

    fn list(&self) -> Result<Vec<Reservation>, storage::Error> {
        let db = self.lock()?;
        let rows = db.reservations().map_err(|_| storage::Error::ReservationStore)?;
        Ok(rows
            .into_iter()
            .map(|row| Reservation {
                transaction_id: operation_from_request(row.transaction_id),
                account_id: row.account_id,
                bytes: row.reserved_bytes,
            })
            .collect())
    }
}

#[derive(Default)]
pub(crate) struct CapturedCommit {
    inner: Mutex<Option<StorageChange>>,
}

impl CapturedCommit {
    #[cfg(test)]
    pub(crate) fn take(&self) -> Option<StorageChange> {
        self.inner.lock().ok().and_then(|mut inner| inner.take())
    }
}

impl CommitSink for CapturedCommit {
    fn commit(&self, change: &StorageChange) -> Result<(), storage::Error> {
        if let Ok(mut inner) = self.inner.lock() {
            *inner = Some(change.clone());
        }
        Ok(())
    }
}

pub(crate) struct CancelRetry {
    pub cancel: provider_api::CancelFlag,
}

impl RetryControl for CancelRetry {
    fn before_retry(&self, _delay_ms: u64) -> Result<(), storage::Error> {
        if self.cancel.is_cancelled() {
            return Err(storage::Error::Provider(provider_api::Error::cancelled()));
        }
        Ok(())
    }
}

fn capacity(quota: provider_api::QuotaState) -> AccountCapacity {
    match quota {
        provider_api::QuotaState::Finite { total_bytes, used_bytes } => {
            AccountCapacity::Known(total_bytes.saturating_sub(used_bytes))
        }
        provider_api::QuotaState::Unlimited { .. } => AccountCapacity::Unlimited,
        provider_api::QuotaState::Unknown { .. } => AccountCapacity::Unknown,
    }
}

pub(crate) async fn account_spaces(
    state: &CoreState,
    providers: &[(AccountId, Arc<dyn StorageProvider>)],
) -> Result<Vec<AccountSpace>, AppError> {
    let mut spaces = Vec::with_capacity(providers.len());
    for (priority, (account_id, provider)) in providers.iter().enumerate() {
        let record = state.db.account(*account_id)?.ok_or(AppError::AccountNotFound)?;
        if record.status != AccountStatus::Active {
            continue;
        }
        let info = provider.account_info().await?;
        spaces.push(AccountSpace {
            account_id: *account_id,
            status: AccountStatus::Active,
            priority: u32::try_from(priority).unwrap_or(u32::MAX),
            capacity: capacity(info.quota),
            reserved_bytes: state.db.reserved_bytes(*account_id)?,
            headroom_bytes: state.config.placement_headroom(),
        });
    }
    Ok(spaces)
}

pub(crate) fn committed_part(file_id: FileId, part: &CommittedPart) -> PartRecord {
    PartRecord {
        file_id,
        part_index: PartIndex(part.part_index.0),
        byte_offset: part.byte_offset,
        byte_length: part.byte_length,
        account_id: part.account_id,
        provider_object_id: part.provider_object_id.clone(),
        cloud_object_name: part.cloud_object_name,
        provider_hash: part.provider_hash.clone(),
        app_hash: Some(part.app_hash.clone()),
        provider_modified_at: part.provider_modified_at.clone(),
        status: part.status,
    }
}

#[cfg(test)]
mod tests {

    use super::*;
    use storage::{DeleteJournal, OperationId};

    fn operation() -> OperationId {
        OperationId::from_bytes([7u8; 16])
    }

    fn file() -> FileId {
        FileId::from_uuid(uuid::Uuid::from_u128(9))
    }

    #[test]
    fn memory_journal_round_trips_and_lists() {
        let store = MemoryJournalStore::new();
        let journal =
            DeleteJournal::start(operation(), file(), Vec::new(), types::Timestamp { unix_ms: 1 });
        let record = JournalRecord::Delete(journal);
        store.save(&record).unwrap();
        assert!(store.load(&operation()).unwrap().is_some());
        assert_eq!(store.list().unwrap().len(), 1);
        store.remove(&operation()).unwrap();
        assert!(store.load(&operation()).unwrap().is_none());
    }

    #[test]
    fn memory_reservations_replace_release_and_list() {
        let store = MemoryReservations::new();
        let account = AccountId::from_uuid(uuid::Uuid::from_u128(3));
        store
            .set(&Reservation { transaction_id: operation(), account_id: account, bytes: 10 })
            .unwrap();
        store
            .set(&Reservation { transaction_id: operation(), account_id: account, bytes: 20 })
            .unwrap();
        let listed = store.list().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].bytes, 20);
        store.release(&operation(), &account).unwrap();
        assert!(store.list().unwrap().is_empty());
        store
            .set(&Reservation { transaction_id: operation(), account_id: account, bytes: 30 })
            .unwrap();
        store.release_transaction(&operation()).unwrap();
        assert!(store.list().unwrap().is_empty());
    }

    #[test]
    fn captured_commit_keeps_the_storage_change() {
        let commit = CapturedCommit::default();
        let change = StorageChange::DeleteMarked { operation_id: operation(), file_id: file() };
        commit.commit(&change).unwrap();
        assert!(matches!(commit.take(), Some(StorageChange::DeleteMarked { .. })));
        assert!(commit.take().is_none());
    }

    #[test]
    fn cancel_retry_stops_after_a_cancel() {
        let flag = provider_api::CancelFlag::new();
        let retry = CancelRetry { cancel: flag.clone() };
        assert!(retry.before_retry(1).is_ok());
        flag.set();
        assert!(retry.before_retry(1).is_err());
    }

    #[test]
    fn committed_parts_map_to_vault_parts() {
        let part = CommittedPart {
            part_index: PartIndex(0),
            byte_offset: 0,
            byte_length: 3,
            account_id: AccountId::from_uuid(uuid::Uuid::from_u128(4)),
            provider_object_id: types::ProviderObjectId::new("id".to_owned()).unwrap(),
            cloud_object_name: types::CloudObjectName::from_bytes([5u8; 16]),
            provider_hash: None,
            app_hash: types::AppHash { digest: vec![1u8; 32] },
            provider_modified_at: types::ProviderTimestamp::from_provider_string(
                "2026-01-01T00:00:00Z".to_owned(),
            ),
            status: types::PartStatus::Verified,
        };
        let record = committed_part(file(), &part);
        assert_eq!(record.file_id, file());
        assert_eq!(record.byte_length, 3);
        assert_eq!(record.status, types::PartStatus::Verified);
    }
}

#[cfg(test)]
mod durable_tests {
    use super::*;
    use storage::{DeleteJournal, DeleteState, OperationId, UploadJournal};

    fn operation() -> OperationId {
        OperationId::from_bytes([9u8; 16])
    }

    fn file() -> FileId {
        FileId::from_uuid(uuid::Uuid::from_u128(11))
    }

    #[test]
    fn database_journal_store_round_trips_and_marks_terminal_records() {
        let mut database = Database::open_in_memory().unwrap();
        let clock: Arc<dyn Clock> =
            Arc::new(testkit::build_manual_clock(1_700_000_000_000).unwrap());
        {
            let holder = Mutex::new(&mut database);
            let ports = DbStoragePorts::new(&holder, clock);
            let journal = DeleteJournal::start(
                operation(),
                file(),
                Vec::new(),
                types::Timestamp { unix_ms: 1 },
            );
            let record = JournalRecord::Delete(journal);
            ports.save(&record).unwrap();
            assert_eq!(ports.load(&operation()).unwrap(), Some(record.clone()));
            assert_eq!(storage::JournalStore::list(&ports).unwrap(), vec![record.clone()]);
            let mut done = record;
            if let JournalRecord::Delete(journal) = &mut done {
                journal.state = DeleteState::Done;
            }
            ports.save(&done).unwrap();
            assert_eq!(ports.load(&operation()).unwrap(), Some(done));
            ports.remove(&operation()).unwrap();
            assert!(ports.load(&operation()).unwrap().is_none());
        }
        let entries = database.journal_entries(Some(JournalKind::Delete)).unwrap();
        assert!(entries.is_empty());
    }

    #[test]
    fn upload_journal_codec_preserves_plan_and_offsets() {
        let plan = storage::PlacementPlan {
            stored_size: 40,
            parts: vec![storage::PartPlan {
                part_index: types::PartIndex(0),
                byte_offset: 0,
                byte_length: 40,
                account_id: AccountId::from_uuid(uuid::Uuid::from_u128(12)),
            }],
        };
        let mut journal =
            UploadJournal::start(operation(), file(), &plan, types::Timestamp { unix_ms: 2 });
        journal.parts[0].confirmed_offset = 20;
        let record = JournalRecord::Upload(journal);
        let bytes = journal_codec::encode(&record).unwrap();
        assert_eq!(journal_codec::decode(&bytes).unwrap(), record);
    }
}

use std::sync::{Arc, Mutex};

use db::{Database, JournalKind, JournalState};
use storage::{JournalRecord, JournalStore, Reservation, ReservationStore};
use support::Clock;
use types::AccountId;

use crate::journal_codec;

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

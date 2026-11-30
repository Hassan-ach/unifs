#[cfg(test)]
use std::collections::BTreeMap;
use std::sync::Mutex;

use storage::{JournalRecord, JournalStore, Reservation, ReservationStore};
use types::AccountId;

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

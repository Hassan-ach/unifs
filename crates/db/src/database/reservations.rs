use types::{AccountId, ChangeRecordHeader, DeviceId, RequestId, Timestamp};

use crate::error::Error;
use crate::model::{Reservation, SearchHit, SyncState};

use super::*;

impl Database {
    pub fn rebuild(
        &mut self,
        snapshot: &types::SnapshotPayload,
        records: &[ChangeRecordHeader],
        device_id: DeviceId,
        at: Timestamp,
    ) -> Result<crate::model::RebuildOutcome, Error> {
        let mut conn = self.lock()?;
        Self::rebuild_locked(&mut conn, snapshot, records, device_id, at, None)
    }

    pub fn rebuild_with_sync_state(
        &mut self,
        snapshot: &types::SnapshotPayload,
        records: &[ChangeRecordHeader],
        device_id: DeviceId,
        at: Timestamp,
        sync: Option<&SyncState>,
    ) -> Result<crate::model::RebuildOutcome, Error> {
        let mut conn = self.lock()?;
        Self::rebuild_locked(&mut conn, snapshot, records, device_id, at, sync)
    }

    fn rebuild_locked(
        conn: &mut rusqlite::Connection,
        snapshot: &types::SnapshotPayload,
        records: &[ChangeRecordHeader],
        device_id: DeviceId,
        at: Timestamp,
        sync: Option<&SyncState>,
    ) -> Result<crate::model::RebuildOutcome, Error> {
        let tx = conn.transaction()?;
        let outcome = crate::rebuild::rebuild_in(&tx, snapshot, records, device_id, at)?;
        if let Some(sync) = sync {
            crate::control::write_sync_state(&tx, sync)?;
        }
        tx.commit()?;
        Ok(outcome)
    }

    pub fn search(&self, query: &str, limit: u32) -> Result<Vec<SearchHit>, Error> {
        let conn = self.lock()?;
        crate::search::search(&conn, query, limit)
    }

    pub fn reserve(
        &mut self,
        transaction_id: RequestId,
        account_id: AccountId,
        bytes: u64,
    ) -> Result<(), Error> {
        let conn = self.lock()?;
        crate::control::reserve(&conn, transaction_id, account_id, bytes)
    }

    pub fn release_reservation(
        &mut self,
        transaction_id: RequestId,
        account_id: AccountId,
    ) -> Result<bool, Error> {
        let conn = self.lock()?;
        crate::control::release_reservation(&conn, transaction_id, account_id)
    }

    pub fn release_transaction(&mut self, transaction_id: RequestId) -> Result<u64, Error> {
        let conn = self.lock()?;
        crate::control::release_transaction(&conn, transaction_id)
    }

    pub fn reserved_bytes(&self, account_id: AccountId) -> Result<u64, Error> {
        let conn = self.lock()?;
        crate::control::reserved_bytes(&conn, account_id)
    }

    pub fn reservations(&self) -> Result<Vec<Reservation>, Error> {
        let conn = self.lock()?;
        crate::control::reservations(&conn)
    }

    pub fn release_orphaned_reservations(&mut self) -> Result<u64, Error> {
        let conn = self.lock()?;
        crate::control::release_orphaned_reservations(&conn)
    }

    pub fn sync_state(&self) -> Result<SyncState, Error> {
        let conn = self.lock()?;
        crate::control::read_sync_state(&conn)
    }

    pub fn set_sync_state(&mut self, state: &SyncState) -> Result<(), Error> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        crate::control::write_sync_state(&tx, state)?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod test_support;

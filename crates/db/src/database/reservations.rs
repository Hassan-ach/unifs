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
        self.rebuild_with_sync_state(snapshot, records, device_id, at, None)
    }

    pub fn rebuild_with_sync_state(
        &mut self,
        snapshot: &types::SnapshotPayload,
        records: &[ChangeRecordHeader],
        device_id: DeviceId,
        at: Timestamp,
        sync: Option<&SyncState>,
    ) -> Result<crate::model::RebuildOutcome, Error> {
        let tx = self.conn.transaction()?;
        let outcome = crate::rebuild::rebuild_in(&tx, snapshot, records, device_id, at)?;
        if let Some(sync) = sync {
            crate::control::write_sync_state(&tx, sync)?;
        }
        tx.commit()?;
        Ok(outcome)
    }

    pub fn search(&self, query: &str, limit: u32) -> Result<Vec<SearchHit>, Error> {
        crate::search::search(&self.conn, query, limit)
    }

    pub fn reserve(
        &mut self,
        transaction_id: RequestId,
        account_id: AccountId,
        bytes: u64,
    ) -> Result<(), Error> {
        crate::control::reserve(&self.conn, transaction_id, account_id, bytes)
    }

    pub fn release_reservation(
        &mut self,
        transaction_id: RequestId,
        account_id: AccountId,
    ) -> Result<bool, Error> {
        crate::control::release_reservation(&self.conn, transaction_id, account_id)
    }

    pub fn release_transaction(&mut self, transaction_id: RequestId) -> Result<u64, Error> {
        crate::control::release_transaction(&self.conn, transaction_id)
    }

    pub fn reserved_bytes(&self, account_id: AccountId) -> Result<u64, Error> {
        crate::control::reserved_bytes(&self.conn, account_id)
    }

    pub fn reservations(&self) -> Result<Vec<Reservation>, Error> {
        crate::control::reservations(&self.conn)
    }

    pub fn release_orphaned_reservations(&mut self) -> Result<u64, Error> {
        crate::control::release_orphaned_reservations(&self.conn)
    }

    pub fn sync_state(&self) -> Result<SyncState, Error> {
        crate::control::read_sync_state(&self.conn)
    }

    pub fn set_sync_state(&mut self, state: &SyncState) -> Result<(), Error> {
        let tx = self.conn.transaction()?;
        crate::control::write_sync_state(&tx, state)?;
        tx.commit()?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn connection(&self) -> &Connection {
        &self.conn
    }
}

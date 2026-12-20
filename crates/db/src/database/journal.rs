use types::{ChangeRecordHeader, RequestId, Timestamp, ValidateShape, VaultOp, VaultRevision};

use crate::error::Error;
use crate::model::{ApplyOutcome, JournalEntry, JournalKind, JournalState};

use super::{meta_store::*, *};

use crate::database::{insert_journal, read_journal_entry, set_journal_state};

impl Database {
    pub fn append_journal(
        &mut self,
        operation_id: RequestId,
        kind: JournalKind,
        payload: &[u8],
        at: Timestamp,
    ) -> Result<(), Error> {
        let conn = self.lock()?;
        insert_journal(&conn, operation_id, kind, JournalState::Pending, payload, at)
    }

    pub fn append_vault_op(
        &mut self,
        operation_id: RequestId,
        revision: VaultRevision,
        op: &VaultOp,
        at: Timestamp,
    ) -> Result<(), Error> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        crate::apply::insert_guarded_entry(&tx, operation_id, revision, op, at)?;
        tx.commit()?;
        Ok(())
    }

    pub fn mark_journal_failed(
        &mut self,
        operation_id: RequestId,
        at: Timestamp,
    ) -> Result<(), Error> {
        let conn = self.lock()?;
        let entry = read_journal_entry(&conn, operation_id)?.ok_or_else(Error::journal_missing)?;
        if entry.state != JournalState::Pending {
            return Err(Error::journal_not_pending());
        }
        set_journal_state(&conn, operation_id, JournalState::Failed, at)
    }

    pub fn journal_entry(&self, operation_id: RequestId) -> Result<Option<JournalEntry>, Error> {
        let conn = self.lock()?;
        read_journal_entry(&conn, operation_id)
    }

    pub fn update_journal_payload(
        &mut self,
        operation_id: RequestId,
        payload: &[u8],
        at: Timestamp,
    ) -> Result<(), Error> {
        let conn = self.lock()?;
        let entry = read_journal_entry(&conn, operation_id)?.ok_or_else(Error::journal_missing)?;
        if entry.state != JournalState::Pending {
            return Err(Error::journal_not_pending());
        }
        conn.execute(
            "UPDATE journal SET payload = ?1, updated_at = ?2 WHERE operation_id = ?3",
            rusqlite::params![payload, at.unix_ms, operation_id.wire_bytes().to_vec()],
        )?;
        Ok(())
    }

    pub fn mark_journal_applied(
        &mut self,
        operation_id: RequestId,
        at: Timestamp,
    ) -> Result<(), Error> {
        let conn = self.lock()?;
        let entry = read_journal_entry(&conn, operation_id)?.ok_or_else(Error::journal_missing)?;
        if entry.state != JournalState::Pending {
            return Err(Error::journal_not_pending());
        }
        set_journal_state(&conn, operation_id, JournalState::Applied, at)
    }

    pub fn remove_journal_entry(&mut self, operation_id: RequestId) -> Result<(), Error> {
        let conn = self.lock()?;
        conn.execute(
            "DELETE FROM journal WHERE operation_id = ?1",
            [operation_id.wire_bytes().to_vec()],
        )?;
        Ok(())
    }

    pub fn prune_journal(&self, retain: usize) -> Result<usize, Error> {
        let conn = self.lock()?;
        let retain = i64::try_from(retain).unwrap_or(i64::MAX);
        let deleted = conn.execute(
            "DELETE FROM journal
             WHERE state = ?1
               AND operation_id NOT IN (
                   SELECT operation_id FROM journal
                   WHERE state = ?1
                   ORDER BY created_at DESC, operation_id DESC
                   LIMIT ?2
               )",
            rusqlite::params![JournalState::Applied.as_str(), retain],
        )?;
        Ok(deleted)
    }

    pub fn apply(
        &mut self,
        revision: VaultRevision,
        op: &VaultOp,
        operation_id: RequestId,
        at: Timestamp,
    ) -> Result<ApplyOutcome, Error> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let outcome = crate::apply::apply_guarded(&tx, revision, op, operation_id, at)?;
        tx.commit()?;
        Ok(outcome)
    }

    pub fn commit_op(
        &mut self,
        operation_id: RequestId,
        revision: VaultRevision,
        op: &VaultOp,
        at: Timestamp,
    ) -> Result<ApplyOutcome, Error> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        crate::apply::insert_guarded_entry(&tx, operation_id, revision, op, at)?;
        let outcome = crate::apply::apply_guarded(&tx, revision, op, operation_id, at)?;
        tx.commit()?;
        Ok(outcome)
    }

    pub fn apply_change_record(
        &mut self,
        record: &ChangeRecordHeader,
        operation_ids: &[RequestId],
        at: Timestamp,
    ) -> Result<Vec<ApplyOutcome>, Error> {
        record.validate_shape().map_err(|_| Error::record_sequence())?;
        let mut conn = self.lock()?;
        if read_vault_id(&conn)? != Some(record.vault_id) {
            return Err(Error::record_sequence());
        }
        let current = read_local_revision(&conn)?;
        if record.revision.0 != current.0 + 1 || record.base_revision != current {
            return Err(Error::record_sequence());
        }
        if operation_ids.len() != record.operations.len() {
            return Err(Error::record_sequence());
        }
        let tx = conn.transaction()?;
        let mut outcomes = Vec::with_capacity(record.operations.len());
        for (op, operation_id) in record.operations.iter().zip(operation_ids) {
            crate::apply::insert_guarded_entry(&tx, *operation_id, record.revision, op, at)?;
            outcomes.push(crate::apply::apply_guarded(
                &tx,
                record.revision,
                op,
                *operation_id,
                at,
            )?);
        }
        tx.commit()?;
        Ok(outcomes)
    }

    pub fn journal_entries(&self, kind: Option<JournalKind>) -> Result<Vec<JournalEntry>, Error> {
        let conn = self.lock()?;
        let raw = match kind {
            Some(kind) => {
                let mut statement = conn.prepare(
                    "SELECT operation_id, kind, state, payload, created_at, updated_at
                     FROM journal WHERE kind = ?1 ORDER BY created_at, operation_id",
                )?;
                let rows = statement.query_map([kind.as_str()], journal_raw)?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
            None => {
                let mut statement = conn.prepare(
                    "SELECT operation_id, kind, state, payload, created_at, updated_at
                     FROM journal ORDER BY created_at, operation_id",
                )?;
                let rows = statement.query_map([], journal_raw)?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
        };
        raw.into_iter().map(journal_from_raw).collect()
    }

    pub fn journal_entries_filtered(
        &self,
        kind: Option<JournalKind>,
        state: Option<JournalState>,
        limit: u32,
    ) -> Result<Vec<JournalEntry>, Error> {
        let conn = self.lock()?;
        let mut sql = String::from(
            "SELECT operation_id, kind, state, payload, created_at, updated_at FROM journal",
        );
        let mut filters = Vec::new();
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if let Some(kind) = kind {
            filters.push("kind = ?");
            params.push(Box::new(kind.as_str()));
        }
        if let Some(state) = state {
            filters.push("state = ?");
            params.push(Box::new(state.as_str()));
        }
        if !filters.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&filters.join(" AND "));
        }
        sql.push_str(" ORDER BY created_at DESC, operation_id DESC LIMIT ?");
        params.push(Box::new(i64::from(limit)));
        let mut statement = conn.prepare(&sql)?;
        let rows = statement.query_map(
            rusqlite::params_from_iter(params.iter().map(|param| param.as_ref())),
            journal_raw,
        )?;
        let raw = rows.collect::<Result<Vec<_>, _>>()?;
        raw.into_iter().map(journal_from_raw).collect()
    }
}

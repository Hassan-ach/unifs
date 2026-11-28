use rusqlite::{Connection, OptionalExtension};
use unifs_types::{AccountId, EnvelopeRevision, RequestId, Timestamp, VaultRevision};

use crate::database::uuid_text;
use crate::error::Error;
use crate::model::{Reservation, SyncState};

const SYNC_REMOTE_REVISION: &str = "remote_revision";
const SYNC_LAST_POLL: &str = "last_poll";
const SYNC_ENVELOPE_REVISION: &str = "envelope_revision";

pub(crate) fn reserve(
    conn: &Connection,
    transaction_id: RequestId,
    account_id: AccountId,
    bytes: u64,
) -> Result<(), Error> {
    let entry = crate::database::read_journal_entry(conn, transaction_id)?
        .ok_or_else(Error::journal_missing)?;
    if entry.state != crate::model::JournalState::Pending {
        return Err(Error::journal_not_pending());
    }
    if !crate::records::account_exists(conn, account_id)? {
        return Err(Error::account_missing());
    }
    let bytes = i64::try_from(bytes).map_err(|_| Error::value_range())?;
    conn.execute(
        "INSERT INTO reservations (transaction_id, account_id, reserved_bytes)
         VALUES (?1, ?2, ?3)
         ON CONFLICT (transaction_id, account_id)
         DO UPDATE SET reserved_bytes = excluded.reserved_bytes",
        rusqlite::params![
            transaction_id.wire_bytes().to_vec(),
            account_id.wire_bytes().to_vec(),
            bytes,
        ],
    )?;
    Ok(())
}

pub(crate) fn release_reservation(
    conn: &Connection,
    transaction_id: RequestId,
    account_id: AccountId,
) -> Result<bool, Error> {
    let removed = conn.execute(
        "DELETE FROM reservations WHERE transaction_id = ?1 AND account_id = ?2",
        rusqlite::params![transaction_id.wire_bytes().to_vec(), account_id.wire_bytes().to_vec(),],
    )?;
    Ok(removed > 0)
}

pub(crate) fn release_transaction(
    conn: &Connection,
    transaction_id: RequestId,
) -> Result<u64, Error> {
    let removed = conn.execute(
        "DELETE FROM reservations WHERE transaction_id = ?1",
        [transaction_id.wire_bytes().to_vec()],
    )?;
    u64::try_from(removed).map_err(|_| Error::value_range())
}

pub(crate) fn reserved_bytes(conn: &Connection, account_id: AccountId) -> Result<u64, Error> {
    let total: i64 = conn.query_row(
        "SELECT COALESCE(SUM(reserved_bytes), 0) FROM reservations WHERE account_id = ?1",
        [account_id.wire_bytes().to_vec()],
        |row| row.get(0),
    )?;
    u64::try_from(total).map_err(|_| Error::value_range())
}

pub(crate) fn reservations(conn: &Connection) -> Result<Vec<Reservation>, Error> {
    let mut statement = conn.prepare(
        "SELECT transaction_id, account_id, reserved_bytes
         FROM reservations ORDER BY transaction_id, account_id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?, row.get::<_, i64>(2)?))
    })?;
    let raw = rows.collect::<Result<Vec<_>, _>>()?;
    raw.into_iter()
        .map(|(transaction, account, bytes)| {
            Ok(Reservation {
                transaction_id: crate::database::request_id_from_bytes(&transaction)?,
                account_id: AccountId::parse_str(&uuid_text(&account)?)
                    .map_err(|_| Error::decode())?,
                reserved_bytes: u64::try_from(bytes).map_err(|_| Error::value_range())?,
            })
        })
        .collect()
}

pub(crate) fn release_orphaned_reservations(conn: &Connection) -> Result<u64, Error> {
    let removed = conn.execute(
        "DELETE FROM reservations
         WHERE NOT EXISTS (
             SELECT 1 FROM journal
             WHERE journal.operation_id = reservations.transaction_id
               AND journal.state = 'pending'
         )",
        [],
    )?;
    u64::try_from(removed).map_err(|_| Error::value_range())
}

fn sync_text(conn: &Connection, key: &str) -> Result<Option<String>, Error> {
    conn.query_row("SELECT value FROM sync_state WHERE key = ?1", [key], |row| {
        row.get::<_, String>(0)
    })
    .optional()
    .map_err(Into::into)
}

pub(crate) fn read_sync_state(conn: &Connection) -> Result<SyncState, Error> {
    let remote_revision = match sync_text(conn, SYNC_REMOTE_REVISION)? {
        Some(value) => {
            Some(VaultRevision(value.parse::<u64>().map_err(|_| Error::meta_invalid())?))
        }
        None => None,
    };
    let last_poll = match sync_text(conn, SYNC_LAST_POLL)? {
        Some(value) => {
            Some(Timestamp { unix_ms: value.parse::<i64>().map_err(|_| Error::meta_invalid())? })
        }
        None => None,
    };
    let envelope_revision = match sync_text(conn, SYNC_ENVELOPE_REVISION)? {
        Some(value) => {
            Some(EnvelopeRevision(value.parse::<u64>().map_err(|_| Error::meta_invalid())?))
        }
        None => None,
    };
    Ok(SyncState { remote_revision, last_poll, envelope_revision })
}

fn write_sync_value(conn: &Connection, key: &str, value: Option<String>) -> Result<(), Error> {
    match value {
        Some(value) => {
            conn.execute(
                "INSERT INTO sync_state (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                rusqlite::params![key, value],
            )?;
            Ok(())
        }
        None => {
            conn.execute("DELETE FROM sync_state WHERE key = ?1", [key])?;
            Ok(())
        }
    }
}

pub(crate) fn write_sync_state(conn: &Connection, state: &SyncState) -> Result<(), Error> {
    write_sync_value(
        conn,
        SYNC_REMOTE_REVISION,
        state.remote_revision.map(|value| value.0.to_string()),
    )?;
    write_sync_value(conn, SYNC_LAST_POLL, state.last_poll.map(|value| value.unix_ms.to_string()))?;
    write_sync_value(
        conn,
        SYNC_ENVELOPE_REVISION,
        state.envelope_revision.map(|value| value.0.to_string()),
    )?;
    Ok(())
}

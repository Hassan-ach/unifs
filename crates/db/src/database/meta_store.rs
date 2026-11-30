use super::*;

use rusqlite::{Connection, OptionalExtension};
use types::{
    DeviceId, PendingVaultOpSummary, RequestId, StorageConfig, Timestamp, ValidateShape, VaultId,
    VaultRevision,
};

use crate::codec;
use crate::error::Error;
use crate::model::{JournalEntry, JournalKind, JournalState, RotationMarker};

type JournalRaw = (Vec<u8>, String, String, Vec<u8>, i64, i64);

pub(super) fn journal_raw(row: &rusqlite::Row<'_>) -> rusqlite::Result<JournalRaw> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?))
}

pub(super) fn journal_from_raw(raw: JournalRaw) -> Result<JournalEntry, Error> {
    let (operation_id, kind, state, payload, created_at, updated_at) = raw;
    Ok(JournalEntry {
        operation_id: request_id_from_bytes(&operation_id)?,
        kind: JournalKind::from_wire(&kind)?,
        state: JournalState::from_wire(&state)?,
        payload,
        created_at: Timestamp { unix_ms: created_at },
        updated_at: Timestamp { unix_ms: updated_at },
    })
}

pub(crate) fn request_id_from_bytes(bytes: &[u8]) -> Result<RequestId, Error> {
    RequestId::parse_str(&uuid_text(bytes)?).map_err(|_| Error::decode())
}

pub(crate) fn uuid_text(bytes: &[u8]) -> Result<String, Error> {
    if bytes.len() != 16 {
        return Err(Error::decode());
    }
    let mut out = String::with_capacity(36);
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        write!(out, "{byte:02x}").map_err(|_| Error::decode())?;
    }
    Ok(out)
}

pub(crate) fn read_vault_id(conn: &Connection) -> Result<Option<VaultId>, Error> {
    let Some(value) = meta_text(conn, META_VAULT_ID)? else {
        return Ok(None);
    };
    VaultId::parse_str(&value).map(Some).map_err(|_| Error::meta_invalid())
}

pub(crate) fn read_device_id(conn: &Connection) -> Result<Option<DeviceId>, Error> {
    let Some(value) = meta_text(conn, META_DEVICE_ID)? else {
        return Ok(None);
    };
    DeviceId::parse_str(&value).map(Some).map_err(|_| Error::meta_invalid())
}

pub(crate) fn write_vault_id(conn: &Connection, value: VaultId) -> Result<(), Error> {
    put_text(conn, META_VAULT_ID, &value.to_string())
}

pub(crate) fn write_device_id(conn: &Connection, value: DeviceId) -> Result<(), Error> {
    put_text(conn, META_DEVICE_ID, &value.to_string())
}

pub(crate) fn clear_projection_meta(conn: &Connection) -> Result<(), Error> {
    for key in
        [META_VAULT_ID, META_LOCAL_REVISION, META_STORAGE_CONFIG, META_PENDING_OPS, META_ROTATION]
    {
        delete_meta(conn, key)?;
    }
    Ok(())
}

pub(crate) fn read_local_revision(conn: &Connection) -> Result<VaultRevision, Error> {
    let Some(value) = meta_text(conn, META_LOCAL_REVISION)? else {
        return Ok(VaultRevision(0));
    };
    let parsed = value.parse::<u64>().map_err(|_| Error::meta_invalid())?;
    Ok(VaultRevision(parsed))
}

pub(crate) fn read_storage_config(conn: &Connection) -> Result<Option<StorageConfig>, Error> {
    let Some(bytes) = meta_blob(conn, META_STORAGE_CONFIG)? else {
        return Ok(None);
    };
    let config: StorageConfig = codec::decode(&bytes)?;
    config.validate_shape().map_err(|_| Error::meta_invalid())?;
    Ok(Some(config))
}

pub(crate) fn read_pending_ops(conn: &Connection) -> Result<Vec<PendingVaultOpSummary>, Error> {
    let Some(bytes) = meta_blob(conn, META_PENDING_OPS)? else {
        return Ok(Vec::new());
    };
    let mut pending: Vec<PendingVaultOpSummary> = codec::decode(&bytes)?;
    for summary in &pending {
        summary.validate_shape().map_err(|_| Error::meta_invalid())?;
    }
    pending.sort_by(|left, right| left.op_id.as_bytes().cmp(right.op_id.as_bytes()));
    Ok(pending)
}

pub(crate) fn read_rotation_marker(conn: &Connection) -> Result<Option<RotationMarker>, Error> {
    let Some(bytes) = meta_blob(conn, META_ROTATION)? else {
        return Ok(None);
    };
    codec::decode(&bytes).map(Some)
}

pub(crate) fn write_local_revision(conn: &Connection, value: VaultRevision) -> Result<(), Error> {
    put_text(conn, META_LOCAL_REVISION, &value.0.to_string())
}

pub(crate) fn write_storage_config(conn: &Connection, value: &StorageConfig) -> Result<(), Error> {
    let encoded = codec::encode(value)?;
    put_blob(conn, META_STORAGE_CONFIG, &encoded)
}

pub(crate) fn write_pending_ops(
    conn: &Connection,
    value: &[PendingVaultOpSummary],
) -> Result<(), Error> {
    let encoded = codec::encode(&value)?;
    put_blob(conn, META_PENDING_OPS, &encoded)
}

pub(crate) fn write_rotation_marker(
    conn: &Connection,
    value: Option<&RotationMarker>,
) -> Result<(), Error> {
    match value {
        Some(marker) => {
            let encoded = codec::encode(marker)?;
            put_blob(conn, META_ROTATION, &encoded)
        }
        None => delete_meta(conn, META_ROTATION),
    }
}

pub(crate) fn read_journal_entry(
    conn: &Connection,
    operation_id: RequestId,
) -> Result<Option<JournalEntry>, Error> {
    let raw = conn
        .query_row(
            "SELECT operation_id, kind, state, payload, created_at, updated_at
             FROM journal WHERE operation_id = ?1",
            [operation_id.wire_bytes().to_vec()],
            journal_raw,
        )
        .optional()?;
    raw.map(journal_from_raw).transpose()
}

pub(crate) fn insert_journal(
    conn: &Connection,
    operation_id: RequestId,
    kind: JournalKind,
    state: JournalState,
    payload: &[u8],
    at: Timestamp,
) -> Result<(), Error> {
    if read_journal_entry(conn, operation_id)?.is_some() {
        return Err(Error::journal_exists());
    }
    conn.execute(
        "INSERT INTO journal (operation_id, kind, state, payload, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        rusqlite::params![
            operation_id.wire_bytes().to_vec(),
            kind.as_str(),
            state.as_str(),
            payload,
            at.unix_ms,
        ],
    )?;
    Ok(())
}

pub(crate) fn set_journal_state(
    conn: &Connection,
    operation_id: RequestId,
    state: JournalState,
    at: Timestamp,
) -> Result<(), Error> {
    conn.execute(
        "UPDATE journal SET state = ?1, updated_at = ?2 WHERE operation_id = ?3",
        rusqlite::params![state.as_str(), at.unix_ms, operation_id.wire_bytes().to_vec(),],
    )?;
    Ok(())
}

pub(super) fn meta_text(conn: &Connection, key: &str) -> Result<Option<String>, Error> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| row.get::<_, String>(0))
        .optional()
        .map_err(Into::into)
}

pub(super) fn meta_blob(conn: &Connection, key: &str) -> Result<Option<Vec<u8>>, Error> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| row.get::<_, Vec<u8>>(0))
        .optional()
        .map_err(Into::into)
}

pub(super) fn put_text(conn: &Connection, key: &str, value: &str) -> Result<(), Error> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, value],
    )?;
    Ok(())
}

pub(super) fn put_blob(conn: &Connection, key: &str, value: &[u8]) -> Result<(), Error> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, value],
    )?;
    Ok(())
}

pub(super) fn delete_meta(conn: &Connection, key: &str) -> Result<(), Error> {
    conn.execute("DELETE FROM meta WHERE key = ?1", [key])?;
    Ok(())
}

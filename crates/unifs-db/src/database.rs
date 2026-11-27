use std::fmt::Write as _;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension};
use rusqlite_migration::{Migrations, M};
use unifs_types::{
    DeviceId, PendingVaultOpSummary, RequestId, StorageConfig, Timestamp, ValidateShape, VaultId,
};

use crate::codec;
use crate::error::Error;
use crate::model::{JournalEntry, JournalKind, JournalState, RotationMarker};
use crate::schema::{SCHEMA_V1, SCHEMA_VERSION};

const META_SCHEMA_VERSION: &str = "schema_version";
const META_VAULT_ID: &str = "vault_id";
const META_DEVICE_ID: &str = "device_id";
const META_LOCAL_REVISION: &str = "local_revision";
const META_STORAGE_CONFIG: &str = "storage_config";
const META_PENDING_OPS: &str = "pending_ops";
const META_ROTATION: &str = "rotation";

#[derive(Debug)]
pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, Error> {
        let mut conn = Connection::open(path).map_err(|_| Error::open_failed())?;
        Self::prepare(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> Result<Self, Error> {
        let mut conn = Connection::open_in_memory()?;
        Self::prepare(&mut conn)?;
        Ok(Self { conn })
    }

    fn prepare(conn: &mut Connection) -> Result<(), Error> {
        conn.pragma_update(None, "foreign_keys", 1)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        let migrations = Migrations::new(vec![M::up(SCHEMA_V1)]);
        migrations.to_latest(conn).map_err(|error| match error {
            rusqlite_migration::Error::InvalidUserVersion
            | rusqlite_migration::Error::Unrecognized(_) => Error::schema_migration(),
            _ => Error::schema_unsupported(),
        })?;
        let user_version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if user_version != SCHEMA_VERSION {
            return Err(Error::schema_unsupported());
        }
        match meta_text(conn, META_SCHEMA_VERSION)? {
            None => {
                put_text(conn, META_SCHEMA_VERSION, &SCHEMA_VERSION.to_string())?;
            }
            Some(value) => {
                let parsed = value.parse::<i64>().map_err(|_| Error::schema_unsupported())?;
                if parsed != SCHEMA_VERSION {
                    return Err(Error::schema_unsupported());
                }
            }
        }
        Ok(())
    }

    pub fn schema_version(&self) -> Result<u32, Error> {
        let value = meta_text(&self.conn, META_SCHEMA_VERSION)?.ok_or_else(Error::meta_invalid)?;
        let parsed = value.parse::<u32>().map_err(|_| Error::meta_invalid())?;
        Ok(parsed)
    }

    pub fn initialize_vault(
        &mut self,
        vault_id: VaultId,
        device_id: DeviceId,
        storage_config: &StorageConfig,
    ) -> Result<(), Error> {
        storage_config.validate_shape().map_err(|_| Error::meta_invalid())?;
        if let Some(existing) = self.device_id()? {
            if existing != device_id {
                return Err(Error::device_mismatch());
            }
        }
        if self.vault_id()?.is_some() {
            return Err(Error::already_initialized());
        }
        let config = codec::encode(storage_config)?;
        let pending = codec::encode(&Vec::<PendingVaultOpSummary>::new())?;
        let transaction_id = vault_id.to_string();
        let device = device_id.to_string();
        let tx = self.conn.transaction()?;
        put_text(&tx, META_VAULT_ID, &transaction_id)?;
        put_text(&tx, META_DEVICE_ID, &device)?;
        put_text(&tx, META_LOCAL_REVISION, "0")?;
        put_blob(&tx, META_STORAGE_CONFIG, &config)?;
        put_blob(&tx, META_PENDING_OPS, &pending)?;
        delete_meta(&tx, META_ROTATION)?;
        tx.commit()?;
        Ok(())
    }

    pub fn vault_id(&self) -> Result<Option<VaultId>, Error> {
        let Some(value) = meta_text(&self.conn, META_VAULT_ID)? else {
            return Ok(None);
        };
        VaultId::parse_str(&value).map(Some).map_err(|_| Error::meta_invalid())
    }

    pub fn device_id(&self) -> Result<Option<DeviceId>, Error> {
        let Some(value) = meta_text(&self.conn, META_DEVICE_ID)? else {
            return Ok(None);
        };
        DeviceId::parse_str(&value).map(Some).map_err(|_| Error::meta_invalid())
    }

    pub fn local_revision(&self) -> Result<unifs_types::VaultRevision, Error> {
        let Some(value) = meta_text(&self.conn, META_LOCAL_REVISION)? else {
            return Ok(unifs_types::VaultRevision(0));
        };
        let parsed = value.parse::<u64>().map_err(|_| Error::meta_invalid())?;
        Ok(unifs_types::VaultRevision(parsed))
    }

    pub fn storage_config(&self) -> Result<Option<StorageConfig>, Error> {
        let Some(bytes) = meta_blob(&self.conn, META_STORAGE_CONFIG)? else {
            return Ok(None);
        };
        let config: StorageConfig = codec::decode(&bytes)?;
        config.validate_shape().map_err(|_| Error::meta_invalid())?;
        Ok(Some(config))
    }

    pub fn pending_ops(&self) -> Result<Vec<PendingVaultOpSummary>, Error> {
        let Some(bytes) = meta_blob(&self.conn, META_PENDING_OPS)? else {
            return Ok(Vec::new());
        };
        let mut pending: Vec<PendingVaultOpSummary> = codec::decode(&bytes)?;
        for summary in &pending {
            summary.validate_shape().map_err(|_| Error::meta_invalid())?;
        }
        pending.sort_by(|left, right| left.op_id.as_bytes().cmp(right.op_id.as_bytes()));
        Ok(pending)
    }

    pub fn rotation_marker(&self) -> Result<Option<RotationMarker>, Error> {
        let Some(bytes) = meta_blob(&self.conn, META_ROTATION)? else {
            return Ok(None);
        };
        codec::decode(&bytes).map(Some)
    }

    pub fn append_journal(
        &mut self,
        operation_id: RequestId,
        kind: JournalKind,
        payload: &[u8],
        at: Timestamp,
    ) -> Result<(), Error> {
        if self.journal_entry(operation_id)?.is_some() {
            return Err(Error::journal_exists());
        }
        self.conn.execute(
            "INSERT INTO journal (operation_id, kind, state, payload, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            rusqlite::params![
                operation_id.wire_bytes().to_vec(),
                kind.as_str(),
                JournalState::Pending.as_str(),
                payload,
                at.unix_ms,
            ],
        )?;
        Ok(())
    }

    pub fn mark_journal_failed(
        &mut self,
        operation_id: RequestId,
        at: Timestamp,
    ) -> Result<(), Error> {
        let entry = self.journal_entry(operation_id)?.ok_or_else(Error::journal_missing)?;
        if entry.state != JournalState::Pending {
            return Err(Error::journal_not_pending());
        }
        self.conn.execute(
            "UPDATE journal SET state = ?1, updated_at = ?2 WHERE operation_id = ?3",
            rusqlite::params![
                JournalState::Failed.as_str(),
                at.unix_ms,
                operation_id.wire_bytes().to_vec(),
            ],
        )?;
        Ok(())
    }

    pub fn journal_entry(&self, operation_id: RequestId) -> Result<Option<JournalEntry>, Error> {
        let raw = self
            .conn
            .query_row(
                "SELECT operation_id, kind, state, payload, created_at, updated_at
                 FROM journal WHERE operation_id = ?1",
                [operation_id.wire_bytes().to_vec()],
                journal_raw,
            )
            .optional()?;
        raw.map(journal_from_raw).transpose()
    }

    pub fn journal_entries(&self, kind: Option<JournalKind>) -> Result<Vec<JournalEntry>, Error> {
        let raw = match kind {
            Some(kind) => {
                let mut statement = self.conn.prepare(
                    "SELECT operation_id, kind, state, payload, created_at, updated_at
                     FROM journal WHERE kind = ?1 ORDER BY created_at, operation_id",
                )?;
                let rows = statement.query_map([kind.as_str()], journal_raw)?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
            None => {
                let mut statement = self.conn.prepare(
                    "SELECT operation_id, kind, state, payload, created_at, updated_at
                     FROM journal ORDER BY created_at, operation_id",
                )?;
                let rows = statement.query_map([], journal_raw)?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
        };
        raw.into_iter().map(journal_from_raw).collect()
    }

    #[cfg(test)]
    pub(crate) fn connection(&self) -> &Connection {
        &self.conn
    }
}

type JournalRaw = (Vec<u8>, String, String, Vec<u8>, i64, i64);

fn journal_raw(row: &rusqlite::Row<'_>) -> rusqlite::Result<JournalRaw> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?))
}

fn journal_from_raw(raw: JournalRaw) -> Result<JournalEntry, Error> {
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

fn meta_text(conn: &Connection, key: &str) -> Result<Option<String>, Error> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| row.get::<_, String>(0))
        .optional()
        .map_err(Into::into)
}

fn meta_blob(conn: &Connection, key: &str) -> Result<Option<Vec<u8>>, Error> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| row.get::<_, Vec<u8>>(0))
        .optional()
        .map_err(Into::into)
}

fn put_text(conn: &Connection, key: &str, value: &str) -> Result<(), Error> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, value],
    )?;
    Ok(())
}

fn put_blob(conn: &Connection, key: &str, value: &[u8]) -> Result<(), Error> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, value],
    )?;
    Ok(())
}

fn delete_meta(conn: &Connection, key: &str) -> Result<(), Error> {
    conn.execute("DELETE FROM meta WHERE key = ?1", [key])?;
    Ok(())
}

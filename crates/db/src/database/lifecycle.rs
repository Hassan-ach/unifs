use std::path::Path;

use rusqlite::Connection;
use rusqlite_migration::{Migrations, M};
use types::{RequestId, Timestamp};

use crate::error::Error;
use crate::schema::{LOCAL_SCHEMA_V1, SCHEMA_V1, SCHEMA_V2, SCHEMA_V3, SCHEMA_VERSION};

use super::{meta_store::*, *};

impl Database {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, Error> {
        let mut conn = Connection::open(path).map_err(|_| Error::open_failed())?;
        Self::prepare(&mut conn)?;
        Ok(Self { conn: Arc::new(Mutex::new(conn)) })
    }

    pub fn open_in_memory() -> Result<Self, Error> {
        let mut conn = Connection::open_in_memory()?;
        Self::prepare(&mut conn)?;
        Ok(Self { conn: Arc::new(Mutex::new(conn)) })
    }

    pub fn open_local(path: impl AsRef<Path>) -> Result<Self, Error> {
        let mut conn = Connection::open(path).map_err(|_| Error::open_failed())?;
        Self::prepare_local(&mut conn)?;
        Ok(Self { conn: Arc::new(Mutex::new(conn)) })
    }

    pub fn open_in_memory_local() -> Result<Self, Error> {
        let mut conn = Connection::open_in_memory()?;
        Self::prepare_local(&mut conn)?;
        Ok(Self { conn: Arc::new(Mutex::new(conn)) })
    }

    fn configure(conn: &mut Connection) -> Result<(), Error> {
        conn.pragma_update(None, "foreign_keys", 1)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Ok(())
    }

    fn prepare(conn: &mut Connection) -> Result<(), Error> {
        Self::configure(conn)?;
        let migrations =
            Migrations::new(vec![M::up(SCHEMA_V1), M::up(SCHEMA_V2), M::up(SCHEMA_V3)]);
        migrations.to_latest(conn).map_err(Self::migration_error)?;
        let user_version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if user_version != SCHEMA_VERSION {
            return Err(Error::schema_unsupported());
        }
        match meta_text(conn, META_SCHEMA_VERSION)? {
            None => put_text(conn, META_SCHEMA_VERSION, &SCHEMA_VERSION.to_string())?,
            Some(value) => {
                if value == LOCAL_SCHEMA_LABEL {
                    return Err(Error::schema_unsupported());
                }
                let parsed = value.parse::<i64>().map_err(|_| Error::schema_unsupported())?;
                if parsed > SCHEMA_VERSION {
                    return Err(Error::schema_unsupported());
                }
                if parsed != SCHEMA_VERSION {
                    put_text(conn, META_SCHEMA_VERSION, &SCHEMA_VERSION.to_string())?;
                }
            }
        }
        Ok(())
    }

    fn prepare_local(conn: &mut Connection) -> Result<(), Error> {
        Self::configure(conn)?;
        let user_version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if user_version == 0 {
            let tx = conn.transaction()?;
            tx.execute_batch(LOCAL_SCHEMA_V1)?;
            tx.pragma_update(None, "user_version", LOCAL_USER_VERSION)?;
            tx.commit()?;
            put_text(conn, META_SCHEMA_VERSION, LOCAL_SCHEMA_LABEL)?;
        } else if user_version > LOCAL_USER_VERSION {
            return Err(Error::schema_unsupported());
        } else {
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS recovery_ack (
                    vault_id BLOB PRIMARY KEY NOT NULL CHECK (length(vault_id) = 16),
                    acknowledged INTEGER NOT NULL CHECK (acknowledged IN (0, 1))
                );",
            )?;
            if user_version != LOCAL_USER_VERSION {
                conn.pragma_update(None, "user_version", LOCAL_USER_VERSION)?;
            }
        }
        match meta_text(conn, META_SCHEMA_VERSION)? {
            Some(value) if value == LOCAL_SCHEMA_LABEL => Ok(()),
            _ => Err(Error::schema_unsupported()),
        }
    }

    fn migration_error(error: rusqlite_migration::Error) -> Error {
        match error {
            rusqlite_migration::Error::InvalidUserVersion
            | rusqlite_migration::Error::Unrecognized(_) => Error::schema_migration(),
            _ => Error::schema_unsupported(),
        }
    }

    pub fn record_command_completion(
        &mut self,
        request_id: RequestId,
        at: Timestamp,
    ) -> Result<(), Error> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR IGNORE INTO command_results (request_id, completed_at) VALUES (?1, ?2)",
            rusqlite::params![request_id.wire_bytes().as_slice(), at.unix_ms],
        )?;
        Ok(())
    }

    pub fn command_completed(&self, request_id: RequestId) -> Result<bool, Error> {
        let conn = self.lock()?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM command_results WHERE request_id = ?1",
            rusqlite::params![request_id.wire_bytes().as_slice()],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn schema_version(&self) -> Result<u32, Error> {
        let conn = self.lock()?;
        let value = meta_text(&conn, META_SCHEMA_VERSION)?.ok_or_else(Error::meta_invalid)?;
        if value == LOCAL_SCHEMA_LABEL {
            return u32::try_from(SCHEMA_VERSION).map_err(|_| Error::meta_invalid());
        }
        let parsed = value.parse::<u32>().map_err(|_| Error::meta_invalid())?;
        Ok(parsed)
    }
}

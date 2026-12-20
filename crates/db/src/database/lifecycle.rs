use std::path::Path;

use rusqlite::Connection;
use rusqlite_migration::{Migrations, M};
use types::{RequestId, Timestamp};

use crate::error::Error;
use crate::schema::{
    accounts_rebuild_sql, LOCAL_SCHEMA_V1, SCHEMA_V1, SCHEMA_V2, SCHEMA_V3, SCHEMA_VERSION,
};

use super::{meta_store::*, *};

impl Database {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref();
        let mut conn = Connection::open(path).map_err(|_| Error::open_failed())?;
        restrict_database_file(path)?;
        Self::prepare(&mut conn)?;
        Ok(Self { conn: Arc::new(Mutex::new(conn)) })
    }

    pub fn open_in_memory() -> Result<Self, Error> {
        let mut conn = Connection::open_in_memory()?;
        Self::prepare(&mut conn)?;
        Ok(Self { conn: Arc::new(Mutex::new(conn)) })
    }

    pub fn open_local(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref();
        let mut conn = Connection::open(path).map_err(|_| Error::open_failed())?;
        restrict_database_file(path)?;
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
        conn.pragma_update(None, "busy_timeout", 5000)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Ok(())
    }

    fn prepare(conn: &mut Connection) -> Result<(), Error> {
        Self::configure(conn)?;
        truncate_display_identifiers(conn)?;
        conn.pragma_update(None, "foreign_keys", false)?;
        let rebuild = accounts_rebuild_sql("gdrive");
        let migrations = Migrations::new(vec![
            M::up(SCHEMA_V1),
            M::up(SCHEMA_V2),
            M::up(SCHEMA_V3),
            M::up(&rebuild).foreign_key_check(),
        ]);
        let migrated = migrations.to_latest(conn).map_err(Self::migration_error);
        conn.pragma_update(None, "foreign_keys", true)?;
        migrated?;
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
            if user_version < LOCAL_USER_VERSION {
                migrate_local_accounts(conn)?;
            }
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS recovery_ack (
                    vault_id BLOB PRIMARY KEY NOT NULL CHECK (length(vault_id) = 16),
                    acknowledged INTEGER NOT NULL CHECK (acknowledged IN (0, 1))
                );",
            )?;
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

fn restrict_database_file(path: &Path) -> Result<(), Error> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|_| Error::open_failed())?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn migrate_local_accounts(conn: &mut Connection) -> Result<(), Error> {
    truncate_display_identifiers(conn)?;
    conn.pragma_update(None, "foreign_keys", false)?;
    let rebuild = accounts_rebuild_sql("local");
    let migrated = (|| -> Result<(), Error> {
        let tx = conn.transaction()?;
        tx.execute_batch(&rebuild)?;
        tx.pragma_update(None, "user_version", LOCAL_USER_VERSION)?;
        tx.commit()?;
        Ok(())
    })();
    conn.pragma_update(None, "foreign_keys", true)?;
    migrated
}

fn truncate_display_identifiers(conn: &Connection) -> Result<(), Error> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version == 0 || version >= SCHEMA_VERSION {
        return Ok(());
    }
    let limit =
        i64::try_from(types::DISPLAY_IDENTIFIER_MAX_BYTES).map_err(|_| Error::value_range())?;
    let rows: Vec<(Vec<u8>, String)> = {
        let mut statement = conn.prepare(
            "SELECT account_id, display_identifier FROM accounts
             WHERE length(CAST(display_identifier AS BLOB)) > ?1",
        )?;
        let rows = statement.query_map([limit], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (account_id, text) in rows {
        conn.execute(
            "UPDATE accounts SET display_identifier = ?1 WHERE account_id = ?2",
            rusqlite::params![truncate_to_byte_limit(&text), account_id],
        )?;
    }
    Ok(())
}

fn truncate_to_byte_limit(text: &str) -> String {
    let limit = types::DISPLAY_IDENTIFIER_MAX_BYTES;
    if text.len() <= limit {
        return text.to_owned();
    }
    let normalized = types::normalize_nfc(char_prefix(text, limit));
    char_prefix(&normalized, limit).to_owned()
}

fn char_prefix(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.get(..end).unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use types::{AccountRecordPatch, ValidateShape};

    #[test]
    fn truncation_normalizes_a_combining_sequence_to_nfc_within_the_limit() {
        let input = format!("{}e\u{301}tail", "x".repeat(317));
        let migrated = truncate_to_byte_limit(&input);
        assert_eq!(migrated, format!("{}é", "x".repeat(317)));
        assert!(migrated.len() <= types::DISPLAY_IDENTIFIER_MAX_BYTES);
        assert_eq!(types::normalize_nfc(&migrated), migrated);
        let patch = AccountRecordPatch { display_identifier: Some(migrated), ..Default::default() };
        assert!(patch.validate_shape().is_ok());
    }
}

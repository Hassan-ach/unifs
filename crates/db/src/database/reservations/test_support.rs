use std::sync::MutexGuard;

use rusqlite::Connection;

use crate::database::Database;

impl Database {
    pub(crate) fn connection(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap()
    }
}

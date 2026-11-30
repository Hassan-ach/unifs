use rusqlite::Connection;

use crate::database::Database;

impl Database {
    pub(crate) fn connection(&self) -> &Connection {
        &self.conn
    }
}

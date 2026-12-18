use std::fmt::Write as _;
use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::Connection;

use crate::error::Error;
use crate::schema::SCHEMA_VERSION;

const META_SCHEMA_VERSION: &str = "schema_version";
const LOCAL_SCHEMA_LABEL: &str = "local-2";
const LOCAL_USER_VERSION: i64 = SCHEMA_VERSION;
const META_VAULT_ID: &str = "vault_id";
const META_BOOTSTRAP_VAULT_ID: &str = "bootstrap_vault_id";
const META_DEVICE_ID: &str = "device_id";
const META_LOCAL_REVISION: &str = "local_revision";
const META_STORAGE_CONFIG: &str = "storage_config";
const META_PENDING_OPS: &str = "pending_ops";
const META_ROTATION: &str = "rotation";
const META_RECOVERY_LOOKUPS: &str = "recovery_lookups";

#[derive(Clone, Debug)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    fn lock(&self) -> Result<MutexGuard<'_, Connection>, Error> {
        self.conn.lock().map_err(|_| Error::storage_failed())
    }
}

mod journal;
mod lifecycle;
mod meta_store;
mod projection;
mod reservations;
mod vault_meta;

pub(crate) use meta_store::{
    clear_projection_meta, insert_journal, read_device_id, read_journal_entry, read_local_revision,
    read_pending_ops, read_rotation_marker, read_storage_config, read_vault_id,
    request_id_from_bytes, set_journal_state, uuid_text, write_device_id, write_local_revision,
    write_pending_ops, write_rotation_marker, write_storage_config, write_vault_id,
};

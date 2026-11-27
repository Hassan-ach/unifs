use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{Database, Error};
use unifs_types::ErrorKind;

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_path(label: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("unifs-db-{label}-{}-{id}.sqlite", std::process::id()))
}

fn remove_database(path: &PathBuf) {
    let _ = fs::remove_file(path);
    let _ = fs::remove_file(format!("{}-wal", path.display()));
    let _ = fs::remove_file(format!("{}-shm", path.display()));
}

fn schema_objects() -> BTreeSet<String> {
    let entries = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/schema_objects.txt"
    ))
    .unwrap();
    entries.lines().map(str::trim).filter(|line| !line.is_empty()).map(ToOwned::to_owned).collect()
}

fn existing_objects(database: &Database) -> BTreeSet<String> {
    let mut statement = database
        .connection()
        .prepare("SELECT name FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'")
        .unwrap();
    let rows = statement.query_map([], |row| row.get::<_, String>(0)).unwrap();
    rows.map(|row| row.unwrap()).collect()
}

#[test]
fn in_memory_database_contains_every_schema_object() {
    let database = Database::open_in_memory().unwrap();
    let existing = existing_objects(&database);
    for required in schema_objects() {
        assert!(existing.contains(&required), "missing {required}");
    }
}

#[test]
fn schema_version_is_mirrored_in_meta_and_user_version() {
    let database = Database::open_in_memory().unwrap();
    assert_eq!(database.schema_version().unwrap(), 1);
    let user_version: i64 =
        database.connection().pragma_query_value(None, "user_version", |row| row.get(0)).unwrap();
    assert_eq!(user_version, 1);
}

#[test]
fn foreign_keys_are_enabled() {
    let database = Database::open_in_memory().unwrap();
    let enabled: i64 =
        database.connection().pragma_query_value(None, "foreign_keys", |row| row.get(0)).unwrap();
    assert_eq!(enabled, 1);
}

#[test]
fn file_database_open_is_idempotent() {
    let path = temp_path("idempotent");
    let first = Database::open(&path).unwrap();
    assert_eq!(first.schema_version().unwrap(), 1);
    drop(first);
    let second = Database::open(&path).unwrap();
    assert_eq!(second.schema_version().unwrap(), 1);
    drop(second);
    remove_database(&path);
}

#[test]
fn future_user_version_is_rejected() {
    let path = temp_path("future-user-version");
    drop(Database::open(&path).unwrap());
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection.pragma_update(None, "user_version", 9).unwrap();
    drop(connection);
    let error = Database::open(&path).unwrap_err();
    assert_eq!(error.code(), "db.schema.unsupported");
    assert_eq!(error.kind(), ErrorKind::Integrity);
    assert_eq!(error, Error::schema_unsupported());
    remove_database(&path);
}

#[test]
fn future_meta_version_is_rejected() {
    let path = temp_path("future-meta-version");
    drop(Database::open(&path).unwrap());
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection.execute("UPDATE meta SET value = '9' WHERE key = 'schema_version'", []).unwrap();
    drop(connection);
    let error = Database::open(&path).unwrap_err();
    assert_eq!(error.code(), "db.schema.unsupported");
    remove_database(&path);
}

#[test]
fn invalid_sync_state_value_is_rejected() {
    let database = Database::open_in_memory().unwrap();
    database
        .connection()
        .execute("INSERT INTO sync_state (key, value) VALUES ('remote_revision', 'nope')", [])
        .unwrap();
    let error = database.sync_state().unwrap_err();
    assert_eq!(error.code(), "db.meta.invalid_value");
    assert_eq!(error.kind(), ErrorKind::Integrity);
}

#[test]
fn error_catalog_is_stable() {
    let catalog = [
        (Error::open_failed(), "db.open.failed", ErrorKind::Transient),
        (Error::storage_failed(), "db.storage.failed", ErrorKind::Transient),
        (Error::schema_unsupported(), "db.schema.unsupported", ErrorKind::Integrity),
        (Error::schema_migration(), "db.schema.migration", ErrorKind::Bug),
        (Error::uninitialized(), "db.meta.uninitialized", ErrorKind::Integrity),
        (Error::already_initialized(), "db.meta.already_initialized", ErrorKind::Conflict),
        (Error::device_mismatch(), "db.meta.device_mismatch", ErrorKind::Conflict),
        (Error::meta_invalid(), "db.meta.invalid_value", ErrorKind::Integrity),
        (Error::encode(), "db.serialization.encode", ErrorKind::Bug),
        (Error::decode(), "db.serialization.decode", ErrorKind::Integrity),
        (Error::journal_missing(), "db.journal.entry_missing", ErrorKind::Integrity),
        (Error::journal_exists(), "db.journal.entry_exists", ErrorKind::Conflict),
        (Error::journal_not_pending(), "db.journal.entry_not_pending", ErrorKind::Conflict),
        (Error::journal_kind(), "db.journal.kind_mismatch", ErrorKind::Integrity),
        (Error::journal_payload(), "db.journal.payload_mismatch", ErrorKind::Integrity),
        (Error::revision_regression(), "db.journal.revision_regression", ErrorKind::Conflict),
        (Error::invalid_op(), "db.projection.invalid_op", ErrorKind::Integrity),
        (Error::invalid_node(), "db.projection.invalid_node", ErrorKind::Integrity),
        (Error::account_exists(), "db.projection.account_exists", ErrorKind::Conflict),
        (Error::account_missing(), "db.projection.account_missing", ErrorKind::Integrity),
        (Error::account_in_use(), "db.projection.account_in_use", ErrorKind::Conflict),
        (Error::node_exists(), "db.projection.node_exists", ErrorKind::Conflict),
        (Error::node_missing(), "db.projection.node_missing", ErrorKind::Integrity),
        (Error::parent_missing(), "db.projection.parent_missing", ErrorKind::Integrity),
        (Error::parent_not_folder(), "db.projection.parent_not_folder", ErrorKind::Integrity),
        (Error::root_exists(), "db.projection.root_exists", ErrorKind::Conflict),
        (Error::root_not_folder(), "db.projection.root_not_folder", ErrorKind::Integrity),
        (Error::root_delete(), "db.projection.root_delete", ErrorKind::Integrity),
        (Error::root_move(), "db.projection.root_move", ErrorKind::Integrity),
        (Error::cycle(), "db.projection.cycle", ErrorKind::Integrity),
        (Error::not_a_file(), "db.projection.not_a_file", ErrorKind::Integrity),
        (Error::parts_shape(), "db.projection.parts_shape", ErrorKind::Integrity),
        (Error::master_exists(), "db.projection.master_exists", ErrorKind::Conflict),
        (Error::config_unsupported(), "db.projection.config_unsupported", ErrorKind::Integrity),
        (Error::rotation_open(), "db.projection.rotation_open", ErrorKind::Conflict),
        (Error::rotation_missing(), "db.projection.rotation_missing", ErrorKind::Conflict),
        (Error::constraint(), "db.projection.constraint", ErrorKind::Integrity),
        (Error::value_range(), "db.projection.value_range", ErrorKind::Integrity),
        (Error::record_sequence(), "db.rebuild.record_sequence", ErrorKind::Integrity),
        (Error::snapshot_invalid(), "db.rebuild.snapshot_invalid", ErrorKind::Integrity),
        (Error::thumbnail_too_large(), "db.thumbnail.too_large", ErrorKind::Integrity),
    ];
    for (error, code, kind) in catalog {
        assert_eq!(error.code(), code);
        assert_eq!(error.kind(), kind);
        assert_eq!(error.to_string(), code);
    }
}

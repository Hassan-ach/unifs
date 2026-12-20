use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{Database, Error};
use std::collections::HashMap;
use types::{AccountId, AccountRecord, AccountRole, AccountStatus, ErrorKind, ProviderId, VaultId};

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
    let conn = database.connection();
    let mut statement =
        conn.prepare("SELECT name FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'").unwrap();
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
    assert_eq!(database.schema_version().unwrap(), 4);
    let user_version: i64 =
        database.connection().pragma_query_value(None, "user_version", |row| row.get(0)).unwrap();
    assert_eq!(user_version, 4);
}

fn bootstrap_account() -> AccountRecord {
    AccountRecord {
        account_id: AccountId::parse_str("11111111-1111-4111-8111-111111111111").unwrap(),
        provider: ProviderId::Gdrive,
        display_identifier: "user@mock.local".to_owned(),
        status: AccountStatus::Active,
        role: AccountRole::Secondary,
        total_capacity_bytes: Some(10_000),
        used_capacity_bytes: Some(0),
        provider_references: HashMap::new(),
    }
}

fn local_account() -> AccountRecord {
    AccountRecord {
        account_id: AccountId::parse_str("33333333-3333-4333-8333-333333333333").unwrap(),
        provider: ProviderId::Local,
        display_identifier: "user-1@local.invalid".to_owned(),
        status: AccountStatus::Active,
        role: AccountRole::Secondary,
        total_capacity_bytes: Some(10_000),
        used_capacity_bytes: Some(0),
        provider_references: HashMap::new(),
    }
}

#[test]
fn a_local_database_stores_a_local_account() {
    let mut database = Database::open_in_memory_local().expect("local database");
    let record = local_account();
    let vault = VaultId::parse_str("22222222-2222-4222-8222-222222222222").unwrap();

    database.insert_bootstrap_account(&record, vault).unwrap();
    let stored = database.account(record.account_id).unwrap().expect("account");

    assert_eq!(stored.provider, ProviderId::Local);
    assert_eq!(stored.display_identifier, record.display_identifier);
}

#[test]
fn a_cloud_database_rejects_a_local_account() {
    let mut database = Database::open_in_memory().expect("cloud database");
    let vault = VaultId::parse_str("22222222-2222-4222-8222-222222222222").unwrap();

    let error = database.insert_bootstrap_account(&local_account(), vault).unwrap_err();
    assert_eq!(error.code(), "db.projection.constraint");
}

#[test]
fn a_local_database_rejects_a_cloud_account() {
    let mut database = Database::open_in_memory_local().expect("local database");
    let vault = VaultId::parse_str("22222222-2222-4222-8222-222222222222").unwrap();

    let error = database.insert_bootstrap_account(&bootstrap_account(), vault).unwrap_err();
    assert_eq!(error.code(), "db.projection.constraint");
}

#[test]
fn local_database_contains_every_schema_object() {
    let database = Database::open_in_memory_local().unwrap();

    for required in schema_objects() {
        assert!(existing_objects(&database).contains(&required), "missing {required}");
    }
}

#[test]
fn a_local_database_reports_the_shared_schema_version() {
    let database = Database::open_in_memory_local().unwrap();

    assert_eq!(database.schema_version().unwrap(), 4);
}

#[test]
fn opening_a_local_database_twice_is_idempotent() {
    let path = temp_path("local-idempotent");

    drop(Database::open_local(&path).unwrap());
    drop(Database::open_local(&path).unwrap());

    remove_database(&path);
}

#[test]
fn a_local_database_with_a_future_user_version_is_rejected() {
    let path = temp_path("local-future-version");
    drop(Database::open_local(&path).unwrap());
    rusqlite::Connection::open(&path).unwrap().pragma_update(None, "user_version", 99).unwrap();

    let error = Database::open_local(&path).unwrap_err();
    assert_eq!(error.code(), "db.schema.unsupported");

    remove_database(&path);
}

#[test]
fn a_local_database_with_a_cloud_schema_label_is_rejected() {
    let path = temp_path("local-wrong-label");
    drop(Database::open_local(&path).unwrap());
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection.execute("UPDATE meta SET value = '2' WHERE key = 'schema_version'", []).unwrap();
    drop(connection);

    let error = Database::open_local(&path).unwrap_err();
    assert_eq!(error.code(), "db.schema.unsupported");

    remove_database(&path);
}

#[test]
fn cloud_and_local_databases_refuse_each_others_schema() {
    let cloud_path = temp_path("cloud-boundary");
    let local_path = temp_path("local-boundary");

    drop(Database::open(&cloud_path).unwrap());
    drop(Database::open_local(&local_path).unwrap());

    assert_eq!(Database::open_local(&cloud_path).unwrap_err().code(), "db.schema.unsupported");
    assert_eq!(Database::open(&local_path).unwrap_err().code(), "db.schema.unsupported");

    remove_database(&cloud_path);
    remove_database(&local_path);
}

#[test]
fn a_bootstrap_account_is_persisted_with_its_vault_id() {
    let mut database = Database::open_in_memory().unwrap();
    let record = bootstrap_account();
    let bootstrap = VaultId::parse_str("22222222-2222-4222-8222-222222222222").unwrap();

    database.insert_bootstrap_account(&record, bootstrap).unwrap();

    assert_eq!(database.bootstrap_vault_id().unwrap(), Some(bootstrap));
    assert_eq!(database.accounts().unwrap(), vec![record]);
}

#[test]
fn deleting_the_last_bootstrap_account_clears_the_bootstrap_vault_id() {
    let mut database = Database::open_in_memory().unwrap();
    let record = bootstrap_account();
    let bootstrap = VaultId::parse_str("22222222-2222-4222-8222-222222222222").unwrap();
    database.insert_bootstrap_account(&record, bootstrap).unwrap();

    database.delete_bootstrap_account(record.account_id).unwrap();

    assert_eq!(database.bootstrap_vault_id().unwrap(), None);
    assert!(database.accounts().unwrap().is_empty());
}

#[test]
fn the_bootstrap_vault_id_can_be_set_and_cleared() {
    let mut database = Database::open_in_memory().unwrap();
    let bootstrap = VaultId::parse_str("22222222-2222-4222-8222-222222222222").unwrap();

    database.set_bootstrap_vault_id(bootstrap).unwrap();
    assert_eq!(database.bootstrap_vault_id().unwrap(), Some(bootstrap));

    database.clear_bootstrap_vault_id().unwrap();
    assert_eq!(database.bootstrap_vault_id().unwrap(), None);
}

#[test]
fn a_database_without_bootstrap_metadata_starts_unset() {
    let database = Database::open_in_memory().unwrap();

    assert_eq!(database.bootstrap_vault_id().unwrap(), None);
}

#[test]
fn foreign_keys_are_enabled() {
    let database = Database::open_in_memory().unwrap();
    let enabled: i64 =
        database.connection().pragma_query_value(None, "foreign_keys", |row| row.get(0)).unwrap();
    assert_eq!(enabled, 1);
}

fn assert_connection_pragmas(database: &Database) {
    let conn = database.connection();
    let busy_timeout: i64 =
        conn.pragma_query_value(None, "busy_timeout", |row| row.get(0)).unwrap();
    let synchronous: i64 = conn.pragma_query_value(None, "synchronous", |row| row.get(0)).unwrap();
    assert_eq!(busy_timeout, 5000);
    assert_eq!(synchronous, 1);
}

#[test]
fn every_opened_database_sets_a_busy_timeout_and_normal_synchronous() {
    let cloud_path = temp_path("pragmas");
    let cloud = Database::open(&cloud_path).unwrap();
    assert_connection_pragmas(&cloud);
    drop(cloud);
    remove_database(&cloud_path);

    assert_connection_pragmas(&Database::open_in_memory().unwrap());

    let local_path = temp_path("pragmas-local");
    let local = Database::open_local(&local_path).unwrap();
    assert_connection_pragmas(&local);
    drop(local);
    remove_database(&local_path);

    assert_connection_pragmas(&Database::open_in_memory_local().unwrap());
}

#[test]
fn a_second_writer_waits_for_the_first_instead_of_failing() {
    let path = temp_path("busy-timeout");
    let holder = Database::open(&path).unwrap();
    let contender = Database::open(&path).unwrap();

    let guard = holder.connection();
    guard.execute_batch("BEGIN IMMEDIATE").unwrap();
    guard.execute("INSERT INTO meta (key, value) VALUES ('busy_probe_holder', '1')", []).unwrap();

    let writer = std::thread::spawn(move || {
        let conn = contender.connection();
        conn.execute("INSERT INTO meta (key, value) VALUES ('busy_probe_contender', '1')", [])
    });

    std::thread::sleep(std::time::Duration::from_millis(200));
    guard.execute_batch("COMMIT").unwrap();
    drop(guard);

    writer.join().unwrap().unwrap();
    remove_database(&path);
}

#[test]
fn file_database_open_is_idempotent() {
    let path = temp_path("idempotent");
    let first = Database::open(&path).unwrap();
    assert_eq!(first.schema_version().unwrap(), 4);
    drop(first);
    let second = Database::open(&path).unwrap();
    assert_eq!(second.schema_version().unwrap(), 4);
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
fn a_version_one_database_migrates_with_its_data() {
    let path = temp_path("migrate-v1");
    {
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection.execute_batch(crate::schema::SCHEMA_V1).unwrap();
        connection.pragma_update(None, "user_version", 1).unwrap();
        connection
            .execute("INSERT INTO meta (key, value) VALUES ('schema_version', '1')", [])
            .unwrap();
        connection
            .execute(
                "INSERT INTO nodes (node_id, parent_id, kind, name, created_at, modified_at, \
                 mime_type, size_bytes, stored_size_bytes, encryption_mode, key_version, \
                 provider_hash, app_hash, status, media_metadata, thumb_ref) \
                 VALUES (?1, NULL, 'folder', 'Root', 1, 1, NULL, NULL, NULL, 'plain', 1, \
                 NULL, NULL, 'complete', NULL, NULL)",
                rusqlite::params![[1u8; 16].as_slice()],
            )
            .unwrap();
    }
    let database = Database::open(&path).unwrap();
    assert_eq!(database.schema_version().unwrap(), 4);
    let name: String = database
        .connection()
        .query_row(
            "SELECT name FROM nodes WHERE node_id = ?1",
            rusqlite::params![[1u8; 16].as_slice()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(name, "Root");
    let command_results: i64 = database
        .connection()
        .query_row("SELECT COUNT(*) FROM command_results", [], |row| row.get(0))
        .unwrap();
    assert_eq!(command_results, 0);
    remove_database(&path);
}

#[test]
fn a_version_three_database_migrates_accounts_to_the_byte_limit() {
    let path = temp_path("migrate-v3-accounts");
    let account = AccountRecord {
        total_capacity_bytes: None,
        used_capacity_bytes: None,
        ..bootstrap_account()
    };
    let oversized = AccountRecord {
        account_id: AccountId::parse_str("44444444-4444-4444-8444-444444444444").unwrap(),
        display_identifier: "é".repeat(320),
        ..account.clone()
    };
    let truncated = AccountRecord { display_identifier: "é".repeat(160), ..oversized.clone() };
    let reservation = [9u8; 16];
    {
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection.execute_batch(crate::schema::SCHEMA_V1).unwrap();
        connection.execute_batch(crate::schema::SCHEMA_V2).unwrap();
        connection.execute_batch(crate::schema::SCHEMA_V3).unwrap();
        connection.pragma_update(None, "user_version", 3).unwrap();
        connection
            .execute("INSERT INTO meta (key, value) VALUES ('schema_version', '3')", [])
            .unwrap();
        for record in [&account, &oversized] {
            connection
                .execute(
                    "INSERT INTO accounts (
                        account_id, provider, display_identifier, status, role,
                        total_capacity_bytes, used_capacity_bytes, provider_references
                     ) VALUES (?1, 'gdrive', ?2, 'active', 'secondary', NULL, NULL, ?3)",
                    rusqlite::params![
                        record.account_id.wire_bytes().to_vec(),
                        record.display_identifier,
                        crate::codec::encode(&record.provider_references).unwrap(),
                    ],
                )
                .unwrap();
        }
        connection
            .execute(
                "INSERT INTO reservations (transaction_id, account_id, reserved_bytes)
                 VALUES (?1, ?2, 0)",
                rusqlite::params![reservation.as_slice(), account.account_id.wire_bytes().to_vec()],
            )
            .unwrap();
    }

    let database = Database::open(&path).unwrap();
    assert_eq!(database.schema_version().unwrap(), 4);
    let accounts = database.accounts().unwrap();
    assert_eq!(accounts.len(), 2);
    assert!(accounts.contains(&account));
    assert!(accounts.contains(&truncated));

    let conn = database.connection();
    let foreign_key_violations: i64 = conn
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(foreign_key_violations, 0);
    conn.execute(
        "DELETE FROM accounts WHERE account_id = ?1",
        [account.account_id.wire_bytes().to_vec()],
    )
    .unwrap();
    let remaining_reservations: i64 =
        conn.query_row("SELECT COUNT(*) FROM reservations", [], |row| row.get(0)).unwrap();
    assert_eq!(remaining_reservations, 0);
    let account_triggers: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master \
             WHERE type = 'trigger' AND name LIKE 'accounts_%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(account_triggers, 2);
    let insert = |id: [u8; 16], display: &str| {
        conn.execute(
            "INSERT INTO accounts (
                account_id, provider, display_identifier, status, role,
                total_capacity_bytes, used_capacity_bytes, provider_references
             ) VALUES (?1, 'gdrive', ?2, 'active', 'secondary', NULL, NULL, ?3)",
            rusqlite::params![
                id.as_slice(),
                display,
                crate::codec::encode(&HashMap::<String, String>::new()).unwrap(),
            ],
        )
    };
    assert!(insert([7u8; 16], &"é".repeat(160)).is_ok());
    assert!(insert([8u8; 16], &"é".repeat(161)).is_err());
    drop(conn);
    remove_database(&path);
}

#[test]
fn a_version_three_local_database_migrates_accounts_to_the_byte_limit() {
    let path = temp_path("migrate-v3-local-accounts");
    let account =
        AccountRecord { total_capacity_bytes: None, used_capacity_bytes: None, ..local_account() };
    {
        let connection = rusqlite::Connection::open(&path).unwrap();
        let old_schema = crate::schema::LOCAL_SCHEMA_V1
            .replace("length(CAST(display_identifier AS BLOB))", "length(display_identifier)");
        connection.execute_batch(&old_schema).unwrap();
        connection.pragma_update(None, "user_version", 3).unwrap();
        connection
            .execute("INSERT INTO meta (key, value) VALUES ('schema_version', 'local-2')", [])
            .unwrap();
        connection
            .execute(
                "INSERT INTO accounts (
                    account_id, provider, display_identifier, status, role,
                    total_capacity_bytes, used_capacity_bytes, provider_references
                 ) VALUES (?1, 'local', ?2, 'active', 'secondary', NULL, NULL, ?3)",
                rusqlite::params![
                    account.account_id.wire_bytes().to_vec(),
                    &account.display_identifier,
                    crate::codec::encode(&account.provider_references).unwrap(),
                ],
            )
            .unwrap();
    }

    let database = Database::open_local(&path).unwrap();
    assert_eq!(database.schema_version().unwrap(), 4);
    assert_eq!(database.accounts().unwrap(), vec![account]);
    let insert = |display: &str| {
        database.connection().execute(
            "INSERT INTO accounts (
                account_id, provider, display_identifier, status, role,
                total_capacity_bytes, used_capacity_bytes, provider_references
             ) VALUES (?1, 'local', ?2, 'active', 'secondary', NULL, NULL, ?3)",
            rusqlite::params![
                [5u8; 16].as_slice(),
                display,
                crate::codec::encode(&HashMap::<String, String>::new()).unwrap(),
            ],
        )
    };
    assert!(insert(&"é".repeat(161)).is_err());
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

#[test]
fn cloned_handles_share_one_connection_across_threads() {
    let database = Database::open_in_memory().unwrap();
    let clone = database.clone();
    let worker = std::thread::spawn(move || clone.schema_version().unwrap());
    assert_eq!(worker.join().unwrap(), 4);
    assert_eq!(database.schema_version().unwrap(), 4);
}

fn stored_part(account_id: AccountId, index: u32, byte_length: u64) -> types::PartRecord {
    types::PartRecord {
        file_id: types::NodeId::parse_str("55555555-5555-4555-8555-555555555555").unwrap(),
        part_index: types::PartIndex(index),
        byte_offset: u64::from(index) * byte_length,
        byte_length,
        account_id,
        provider_object_id: types::ProviderObjectId::new(format!("object-{index}")).unwrap(),
        cloud_object_name: types::CloudObjectName::parse_hex(&format!("{index:032x}")).unwrap(),
        provider_hash: None,
        app_hash: None,
        provider_modified_at: types::ProviderTimestamp::from_provider_string(
            "2023-11-14T22:13:20Z".to_owned(),
        ),
        status: types::PartStatus::Complete,
    }
}

fn stored_node(id: &str, parent: Option<&str>, kind: types::NodeKind) -> types::NodeRecord {
    let file = kind == types::NodeKind::File;
    types::NodeRecord {
        node_id: types::NodeId::parse_str(id).unwrap(),
        parent_id: parent.map(|parent| types::NodeId::parse_str(parent).unwrap()),
        kind,
        name: if file { "file" } else { "Root" }.to_owned(),
        created_at: types::Timestamp { unix_ms: 0 },
        modified_at: types::Timestamp { unix_ms: 0 },
        mime_type: file.then(|| "text/plain".to_owned()),
        size_bytes: None,
        stored_size_bytes: file.then_some(150),
        encryption_mode: types::EncryptionMode::Plain,
        key_version: types::KeyVersion(1),
        provider_hash: None,
        app_hash: None,
        status: types::NodeStatus::Complete,
        media_metadata: None,
        inline_thumbnail: None,
    }
}

#[test]
fn stored_bytes_are_summed_per_account() {
    let database = Database::open_in_memory().unwrap();
    let first = bootstrap_account();
    let second = AccountRecord {
        account_id: AccountId::parse_str("33333333-3333-4333-8333-333333333333").unwrap(),
        ..bootstrap_account()
    };
    let root = "66666666-6666-4666-8666-666666666666";
    {
        let conn = database.connection();
        crate::records::insert_account(&conn, &first).unwrap();
        crate::records::insert_account(&conn, &second).unwrap();
        crate::records::insert_node(&conn, &stored_node(root, None, types::NodeKind::Folder), None)
            .unwrap();
        crate::records::insert_node(
            &conn,
            &stored_node("55555555-5555-4555-8555-555555555555", Some(root), types::NodeKind::File),
            None,
        )
        .unwrap();
        for (account, index, byte_length) in [(&first, 0, 100u64), (&first, 1, 50), (&second, 2, 7)]
        {
            let part = stored_part(account.account_id, index, byte_length);
            crate::records::insert_part(&conn, &part).unwrap();
        }
    }
    let totals = database.stored_bytes_by_account().unwrap();
    assert_eq!(totals.len(), 2);
    assert_eq!(totals.get(&first.account_id), Some(&150));
    assert_eq!(totals.get(&second.account_id), Some(&7));
}

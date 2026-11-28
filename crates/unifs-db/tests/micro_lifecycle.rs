#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod fixtures;

use unifs_db::{Database, JournalKind, JournalState};
use unifs_types::{AccountRole, AccountStatus, ErrorKind, VaultOp, VaultRevision};

use fixtures::{
    account_id, account_record, device_id, folder_node, plain_storage_config, request,
    snapshot_payload, vault_id, T0, T1, T2,
};

#[test]
fn uninitialized_database_reports_absent_meta() {
    let database = Database::open_in_memory().unwrap();
    assert_eq!(database.schema_version().unwrap(), 1);
    assert!(database.vault_id().unwrap().is_none());
    assert!(database.device_id().unwrap().is_none());
    assert_eq!(database.local_revision().unwrap().0, 0);
    assert!(database.storage_config().unwrap().is_none());
    assert!(database.pending_ops().unwrap().is_empty());
    assert!(database.rotation_marker().unwrap().is_none());
}

#[test]
fn initialization_stores_vault_device_and_configuration() {
    let mut database = Database::open_in_memory().unwrap();
    let config = plain_storage_config();
    database.initialize_vault(vault_id(1), device_id(2), &config).unwrap();
    assert_eq!(database.vault_id().unwrap(), Some(vault_id(1)));
    assert_eq!(database.device_id().unwrap(), Some(device_id(2)));
    assert_eq!(database.local_revision().unwrap().0, 0);
    assert_eq!(database.storage_config().unwrap(), Some(config));
    assert!(database.pending_ops().unwrap().is_empty());
    assert!(database.rotation_marker().unwrap().is_none());
}

#[test]
fn second_initialization_conflicts() {
    let mut database = Database::open_in_memory().unwrap();
    database.initialize_vault(vault_id(1), device_id(2), &plain_storage_config()).unwrap();
    let error =
        database.initialize_vault(vault_id(3), device_id(2), &plain_storage_config()).unwrap_err();
    assert_eq!(error.code(), "db.meta.already_initialized");
    assert_eq!(error.kind(), ErrorKind::Conflict);
    assert_eq!(database.vault_id().unwrap(), Some(vault_id(1)));
}

#[test]
fn initialization_with_another_device_conflicts() {
    let mut database = Database::open_in_memory().unwrap();
    database.initialize_vault(vault_id(1), device_id(2), &plain_storage_config()).unwrap();
    let error =
        database.initialize_vault(vault_id(1), device_id(4), &plain_storage_config()).unwrap_err();
    assert_eq!(error.code(), "db.meta.device_mismatch");
    assert_eq!(database.device_id().unwrap(), Some(device_id(2)));
}

#[test]
fn journal_append_is_pending_with_equal_timestamps() {
    let mut database = Database::open_in_memory().unwrap();
    database.append_journal(request(10), JournalKind::Upload, b"payload", T0).unwrap();
    let entry = database.journal_entry(request(10)).unwrap().unwrap();
    assert_eq!(entry.operation_id, request(10));
    assert_eq!(entry.kind, JournalKind::Upload);
    assert_eq!(entry.state, JournalState::Pending);
    assert_eq!(entry.payload, b"payload");
    assert_eq!(entry.created_at, T0);
    assert_eq!(entry.updated_at, T0);
}

#[test]
fn journal_rejects_duplicate_operation_identifier() {
    let mut database = Database::open_in_memory().unwrap();
    database.append_journal(request(10), JournalKind::Upload, b"payload", T0).unwrap();
    let error =
        database.append_journal(request(10), JournalKind::Delete, b"other", T1).unwrap_err();
    assert_eq!(error.code(), "db.journal.entry_exists");
    assert_eq!(error.kind(), ErrorKind::Conflict);
}

#[test]
fn journal_failure_transition_requires_pending() {
    let mut database = Database::open_in_memory().unwrap();
    database.append_journal(request(10), JournalKind::Upload, b"payload", T0).unwrap();
    database.mark_journal_failed(request(10), T1).unwrap();
    let entry = database.journal_entry(request(10)).unwrap().unwrap();
    assert_eq!(entry.state, JournalState::Failed);
    assert_eq!(entry.updated_at, T1);
    let error = database.mark_journal_failed(request(10), T2).unwrap_err();
    assert_eq!(error.code(), "db.journal.entry_not_pending");
}

#[test]
fn journal_missing_identifier_is_reported() {
    let mut database = Database::open_in_memory().unwrap();
    let error = database.mark_journal_failed(request(99), T0).unwrap_err();
    assert_eq!(error.code(), "db.journal.entry_missing");
    assert!(database.journal_entry(request(99)).unwrap().is_none());
}

#[test]
fn journal_entries_are_filtered_and_ordered() {
    let mut database = Database::open_in_memory().unwrap();
    database.append_journal(request(2), JournalKind::Upload, b"b", T1).unwrap();
    database.append_journal(request(1), JournalKind::VaultApply, b"a", T0).unwrap();
    database.append_journal(request(3), JournalKind::Upload, b"c", T2).unwrap();
    let all = database.journal_entries(None).unwrap();
    assert_eq!(
        all.iter().map(|entry| entry.operation_id).collect::<Vec<_>>(),
        vec![request(1), request(2), request(3)]
    );
    let uploads = database.journal_entries(Some(JournalKind::Upload)).unwrap();
    assert_eq!(uploads.len(), 2);
    assert!(uploads.iter().all(|entry| entry.kind == JournalKind::Upload));
    assert_eq!(uploads[0].payload, b"b");
    assert_eq!(uploads[1].payload, b"c");
}

#[test]
fn journal_identifiers_do_not_collide_with_account_identifiers() {
    let mut database = Database::open_in_memory().unwrap();
    database
        .append_journal(request(account_id(7).as_uuid().as_u128()), JournalKind::Migration, b"", T0)
        .unwrap();
    assert!(database.journal_entry(request(7)).unwrap().is_some());
    assert!(database.journal_entry(request(8)).unwrap().is_none());
}

#[test]
fn two_master_accounts_are_rejected_by_apply_and_rebuild() {
    let mut database = Database::open_in_memory().unwrap();
    let first = account_record(1, AccountRole::Master, AccountStatus::Active, "m1");
    database
        .commit_op(
            request(1),
            VaultRevision(1),
            &VaultOp::AccountAdded { record: first.clone() },
            T0,
        )
        .unwrap();
    let second = account_record(2, AccountRole::Master, AccountStatus::Active, "m2");
    assert!(database
        .commit_op(request(2), VaultRevision(2), &VaultOp::AccountAdded { record: second }, T0,)
        .is_err());
    let mut second_snapshot = snapshot_payload(
        vault_id(1),
        0,
        vec![first, account_record(2, AccountRole::Master, AccountStatus::Active, "m2")],
        vec![folder_node(1, None, "root")],
        Vec::new(),
    );
    assert!(database.rebuild(&second_snapshot, &[], device_id(1), T0).is_err());
    second_snapshot.accounts[1].role = AccountRole::Secondary;
    database.rebuild(&second_snapshot, &[], device_id(1), T0).unwrap();
}

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

mod fixtures;

use db::{Database, JournalEntry, JournalKind, JournalState, JOURNAL_RETAINED_ROWS};
use types::{AccountRole, AccountStatus, ErrorKind, Timestamp, VaultOp, VaultRevision};

use fixtures::{
    account_id, account_record, device_id, folder_node, plain_storage_config, request,
    snapshot_payload, vault_id, T0, T1, T2,
};

#[test]
fn uninitialized_database_reports_absent_meta() {
    let database = Database::open_in_memory().unwrap();
    assert_eq!(database.schema_version().unwrap(), 4);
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
fn journal_entries_filtered_by_kind_state_and_limit_newest_first() {
    let mut database = Database::open_in_memory().unwrap();
    database.append_journal(request(1), JournalKind::Upload, b"a", T0).unwrap();
    database.append_journal(request(2), JournalKind::Delete, b"bb", T1).unwrap();
    database.append_journal(request(3), JournalKind::Upload, b"ccc", T1).unwrap();
    database.append_journal(request(4), JournalKind::Upload, b"dddd", T2).unwrap();
    database.mark_journal_applied(request(4), T2).unwrap();
    database.mark_journal_failed(request(2), T1).unwrap();

    let all = database.journal_entries_filtered(None, None, 10).unwrap();
    assert_eq!(operation_ids(&all), vec![request(4), request(3), request(2), request(1)]);

    let uploads = database.journal_entries_filtered(Some(JournalKind::Upload), None, 10).unwrap();
    assert_eq!(operation_ids(&uploads), vec![request(4), request(3), request(1)]);

    let applied = database.journal_entries_filtered(None, Some(JournalState::Applied), 10).unwrap();
    assert_eq!(operation_ids(&applied), vec![request(4)]);

    let limited = database
        .journal_entries_filtered(Some(JournalKind::Upload), Some(JournalState::Pending), 2)
        .unwrap();
    assert_eq!(operation_ids(&limited), vec![request(3), request(1)]);
    assert_eq!(limited[0].payload, b"ccc");

    assert!(database.journal_entries_filtered(None, None, 0).unwrap().is_empty());
}

fn operation_ids(entries: &[JournalEntry]) -> Vec<types::RequestId> {
    entries.iter().map(|entry| entry.operation_id).collect()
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

fn seed_applied_journal(database: &mut Database, count: u128) {
    for index in 0..count {
        let operation = request(index + 1);
        let at = Timestamp { unix_ms: T0.unix_ms + i64::try_from(index).unwrap() };
        database.append_journal(operation, JournalKind::Upload, b"", at).unwrap();
        database.mark_journal_applied(operation, at).unwrap();
    }
}

#[test]
fn pruning_the_journal_keeps_the_newest_applied_rows_and_unfinished_work() {
    let mut database = Database::open_in_memory().unwrap();
    seed_applied_journal(&mut database, 1005);
    database.append_journal(request(9001), JournalKind::Upload, b"", T0).unwrap();
    database.append_journal(request(9002), JournalKind::Upload, b"", T2).unwrap();
    database.mark_journal_failed(request(9002), T2).unwrap();

    assert_eq!(database.prune_journal(JOURNAL_RETAINED_ROWS).unwrap(), 5);

    let entries = database.journal_entries(None).unwrap();
    let applied: Vec<_> =
        entries.iter().filter(|entry| entry.state == JournalState::Applied).collect();
    assert_eq!(applied.len(), JOURNAL_RETAINED_ROWS);
    assert_eq!(
        applied.iter().map(|entry| entry.operation_id).collect::<Vec<_>>(),
        (6..=1005).map(request).collect::<Vec<_>>()
    );
    for index in 1..=5 {
        assert!(database.journal_entry(request(index)).unwrap().is_none());
    }
    assert!(database.journal_entry(request(1005)).unwrap().is_some());
    assert_eq!(
        database.journal_entry(request(9001)).unwrap().unwrap().state,
        JournalState::Pending
    );
    assert_eq!(database.journal_entry(request(9002)).unwrap().unwrap().state, JournalState::Failed);
    assert_eq!(entries.len(), 1002);

    assert_eq!(database.prune_journal(JOURNAL_RETAINED_ROWS).unwrap(), 0);
}

#[test]
fn pruning_with_zero_retention_removes_only_applied_rows() {
    let mut database = Database::open_in_memory().unwrap();
    seed_applied_journal(&mut database, 2);
    database.append_journal(request(10), JournalKind::Upload, b"", T1).unwrap();
    database.append_journal(request(11), JournalKind::Upload, b"", T1).unwrap();
    database.mark_journal_failed(request(11), T2).unwrap();

    assert_eq!(database.prune_journal(0).unwrap(), 2);

    let entries = database.journal_entries(None).unwrap();
    assert_eq!(
        entries.iter().map(|entry| entry.operation_id).collect::<Vec<_>>(),
        vec![request(10), request(11)]
    );
    assert_eq!(entries[0].state, JournalState::Pending);
    assert_eq!(entries[1].state, JournalState::Failed);
}

#[test]
fn pruning_breaks_equal_timestamps_by_operation_identifier() {
    let mut database = Database::open_in_memory().unwrap();
    for operation in [1, 2, 3] {
        database.append_journal(request(operation), JournalKind::Upload, b"", T0).unwrap();
        database.mark_journal_applied(request(operation), T0).unwrap();
    }

    assert_eq!(database.prune_journal(2).unwrap(), 1);

    assert!(database.journal_entry(request(1)).unwrap().is_none());
    assert!(database.journal_entry(request(2)).unwrap().is_some());
    assert!(database.journal_entry(request(3)).unwrap().is_some());
}

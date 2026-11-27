#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod fixtures;

use unifs_db::{Database, JournalKind, SyncState};
use unifs_types::{AccountRole, AccountStatus, EnvelopeRevision, VaultOp, VaultRevision};

use fixtures::{
    account_id, account_record, device_id, plain_storage_config, request, vault_id, T0, T1,
};

fn initialized() -> Database {
    let mut database = Database::open_in_memory().unwrap();
    database.initialize_vault(vault_id(1), device_id(2), &plain_storage_config()).unwrap();
    database
}

fn commit_ok(database: &mut Database, id: u128, op: &VaultOp) {
    let revision = VaultRevision(database.local_revision().unwrap().0 + 1);
    database.commit_op(request(id), revision, op, T0).unwrap();
}

fn with_accounts() -> Database {
    let mut database = initialized();
    let master = account_record(10, AccountRole::Master, AccountStatus::Active, "master");
    let secondary = account_record(11, AccountRole::Secondary, AccountStatus::Active, "second");
    commit_ok(&mut database, 200, &VaultOp::AccountAdded { record: master });
    commit_ok(&mut database, 201, &VaultOp::AccountAdded { record: secondary });
    database
}

#[test]
fn reserve_requires_a_pending_journal_and_an_existing_account() {
    let mut database = with_accounts();
    database.append_journal(request(10), JournalKind::Upload, b"", T0).unwrap();
    database.reserve(request(10), account_id(10), 100).unwrap();
    assert_eq!(database.reserved_bytes(account_id(10)).unwrap(), 100);

    let error = database.reserve(request(99), account_id(10), 10).unwrap_err();
    assert_eq!(error.code(), "db.journal.entry_missing");

    let error = database.reserve(request(10), account_id(99), 10).unwrap_err();
    assert_eq!(error.code(), "db.projection.account_missing");

    database.mark_journal_failed(request(10), T1).unwrap();
    let error = database.reserve(request(10), account_id(10), 10).unwrap_err();
    assert_eq!(error.code(), "db.journal.entry_not_pending");
}

#[test]
fn reserve_is_absolute_per_transaction_and_sums_per_account() {
    let mut database = with_accounts();
    database.append_journal(request(10), JournalKind::Upload, b"", T0).unwrap();
    database.append_journal(request(11), JournalKind::Upload, b"", T0).unwrap();
    database.reserve(request(10), account_id(10), 100).unwrap();
    database.reserve(request(10), account_id(10), 150).unwrap();
    database.reserve(request(11), account_id(10), 50).unwrap();
    database.reserve(request(10), account_id(11), 25).unwrap();
    assert_eq!(database.reserved_bytes(account_id(10)).unwrap(), 200);
    assert_eq!(database.reserved_bytes(account_id(11)).unwrap(), 25);
    assert_eq!(database.reservations().unwrap().len(), 3);
}

#[test]
fn reservations_are_released_one_or_by_transaction() {
    let mut database = with_accounts();
    database.append_journal(request(10), JournalKind::Upload, b"", T0).unwrap();
    database.reserve(request(10), account_id(10), 100).unwrap();
    database.reserve(request(10), account_id(11), 20).unwrap();
    assert!(database.release_reservation(request(10), account_id(10)).unwrap());
    assert!(!database.release_reservation(request(10), account_id(10)).unwrap());
    assert_eq!(database.release_transaction(request(10)).unwrap(), 1);
    assert_eq!(database.reserved_bytes(account_id(11)).unwrap(), 0);
}

#[test]
fn orphan_sweep_keeps_pending_transactions() {
    let mut database = with_accounts();
    database.append_journal(request(10), JournalKind::Upload, b"", T0).unwrap();
    database.append_journal(request(11), JournalKind::Upload, b"", T0).unwrap();
    database.reserve(request(10), account_id(10), 100).unwrap();
    database.reserve(request(11), account_id(10), 50).unwrap();
    database.mark_journal_failed(request(11), T1).unwrap();
    assert_eq!(database.release_orphaned_reservations().unwrap(), 1);
    assert_eq!(database.reserved_bytes(account_id(10)).unwrap(), 100);
    assert_eq!(database.reservations().unwrap().len(), 1);
}

#[test]
fn sync_state_round_trips_and_clears() {
    let mut database = initialized();
    let state = SyncState {
        remote_revision: Some(VaultRevision(5)),
        last_poll: Some(T0),
        envelope_revision: Some(EnvelopeRevision(3)),
    };
    database.set_sync_state(&state).unwrap();
    assert_eq!(database.sync_state().unwrap(), state);

    let partial = SyncState {
        remote_revision: Some(VaultRevision(6)),
        last_poll: None,
        envelope_revision: None,
    };
    database.set_sync_state(&partial).unwrap();
    assert_eq!(database.sync_state().unwrap(), partial);

    database.set_sync_state(&SyncState::default()).unwrap();
    assert_eq!(database.sync_state().unwrap(), SyncState::default());
}

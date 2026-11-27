#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use support::*;

use uuid::Uuid;

use unifs_types::{
    AccountId, AccountRecord, AccountRecordPatch, AccountRole, AccountStatus, ErrorKind,
    ProviderId, VaultOp, VaultRevision,
};

use unifs_vault::{Error, VaultState};

fn base_state() -> VaultState {
    VaultState::from_snapshot(base_snapshot()).unwrap()
}

fn apply(state: VaultState, operations: Vec<VaultOp>) -> Result<VaultState, Error> {
    let revision = state.revision().0 + 1;
    let change = record(revision, state.revision().0, operations);
    state.apply_change_record(&change)
}

fn new_account(id: AccountId, role: AccountRole) -> AccountRecord {
    AccountRecord {
        account_id: id,
        provider: ProviderId::Gdrive,
        display_identifier: "new@example.test".into(),
        status: AccountStatus::Active,
        role,
        total_capacity_bytes: None,
        used_capacity_bytes: None,
        provider_references: Default::default(),
    }
}

#[test]
fn account_added_inserts_the_record() {
    let id = AccountId::from_uuid(Uuid::from_u128(400));
    let state = apply(
        base_state(),
        vec![VaultOp::AccountAdded { record: new_account(id, AccountRole::Secondary) }],
    )
    .unwrap();
    assert!(state.accounts().contains_key(&id));
    assert_eq!(state.revision(), VaultRevision(2));
}

#[test]
fn duplicate_account_add_is_rejected() {
    let error =
        apply(base_state(), vec![VaultOp::AccountAdded { record: master_account() }]).unwrap_err();
    assert_eq!(error.code(), "vault.replay.account_exists");
}

#[test]
fn account_updated_applies_every_patch_field() {
    let patch = AccountRecordPatch {
        display_identifier: Some("renamed@example.test".into()),
        status: Some(AccountStatus::Disconnected),
        role: Some(AccountRole::Secondary),
        total_capacity_bytes: Some(None),
        used_capacity_bytes: Some(Some(7)),
        provider_references: Some(
            [("folder".to_owned(), "new-folder".to_owned())].into_iter().collect(),
        ),
    };
    let state = apply(
        base_state(),
        vec![VaultOp::AccountUpdated { account_id: secondary_account_id(), patch }],
    )
    .unwrap();
    let account = state.accounts().get(&secondary_account_id()).unwrap();
    assert_eq!(account.display_identifier, "renamed@example.test");
    assert_eq!(account.status, AccountStatus::Disconnected);
    assert_eq!(account.role, AccountRole::Secondary);
    assert_eq!(account.total_capacity_bytes, None);
    assert_eq!(account.used_capacity_bytes, Some(7));
    assert_eq!(account.provider_references.len(), 1);
}

#[test]
fn account_update_of_an_absent_account_is_rejected() {
    let missing = AccountId::from_uuid(Uuid::from_u128(401));
    let error = apply(
        base_state(),
        vec![VaultOp::AccountUpdated {
            account_id: missing,
            patch: AccountRecordPatch {
                status: Some(AccountStatus::Disconnected),
                ..Default::default()
            },
        }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.account_missing");
}

#[test]
fn account_removed_deletes_an_unused_account() {
    let state =
        apply(base_state(), vec![VaultOp::AccountRemoved { account_id: backup_account_id() }])
            .unwrap();
    assert!(!state.accounts().contains_key(&backup_account_id()));
}

#[test]
fn account_removal_is_rejected_while_parts_reference_it() {
    let error =
        apply(base_state(), vec![VaultOp::AccountRemoved { account_id: secondary_account_id() }])
            .unwrap_err();
    assert_eq!(error.code(), "vault.replay.account_in_use");
}

#[test]
fn account_removal_of_an_absent_account_is_rejected() {
    let missing = AccountId::from_uuid(Uuid::from_u128(402));
    let error =
        apply(base_state(), vec![VaultOp::AccountRemoved { account_id: missing }]).unwrap_err();
    assert_eq!(error.code(), "vault.replay.account_missing");
}

#[test]
fn master_can_move_within_one_record() {
    let state = apply(
        base_state(),
        vec![
            VaultOp::AccountUpdated {
                account_id: master_account_id(),
                patch: AccountRecordPatch {
                    role: Some(AccountRole::Secondary),
                    ..Default::default()
                },
            },
            VaultOp::AccountUpdated {
                account_id: secondary_account_id(),
                patch: AccountRecordPatch { role: Some(AccountRole::Master), ..Default::default() },
            },
        ],
    )
    .unwrap();
    let masters =
        state.accounts().values().filter(|account| account.role == AccountRole::Master).count();
    assert_eq!(masters, 1);
    assert_eq!(state.accounts().get(&secondary_account_id()).unwrap().role, AccountRole::Master);
}

#[test]
fn a_second_master_at_record_end_is_rejected() {
    let error = apply(
        base_state(),
        vec![VaultOp::AccountUpdated {
            account_id: secondary_account_id(),
            patch: AccountRecordPatch { role: Some(AccountRole::Master), ..Default::default() },
        }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.invariant");
}

#[test]
fn removing_the_only_master_is_rejected() {
    let error =
        apply(base_state(), vec![VaultOp::AccountRemoved { account_id: master_account_id() }])
            .unwrap_err();
    assert_eq!(error.code(), "vault.replay.invariant");
}

#[test]
fn a_record_must_advance_exactly_one_revision() {
    let error = base_state()
        .apply_change_record(&record(
            3,
            1,
            vec![VaultOp::AccountRemoved { account_id: backup_account_id() }],
        ))
        .unwrap_err();
    assert_eq!(error.code(), "vault.revision.out_of_order");
    assert_eq!(error.stable_kind(), ErrorKind::Conflict);
}

#[test]
fn a_record_base_must_equal_the_live_revision() {
    let error = base_state()
        .apply_change_record(&record(
            2,
            0,
            vec![VaultOp::AccountRemoved { account_id: backup_account_id() }],
        ))
        .unwrap_err();
    assert_eq!(error.code(), "vault.revision.base_mismatch");
    assert_eq!(error.stable_kind(), ErrorKind::Conflict);
}

#[test]
fn a_record_must_belong_to_the_same_vault() {
    let mut change =
        record(2, 1, vec![VaultOp::AccountRemoved { account_id: backup_account_id() }]);
    change.vault_id = unifs_types::VaultId::from_uuid(Uuid::from_u128(2));
    let error = base_state().apply_change_record(&change).unwrap_err();
    assert_eq!(error.code(), "vault.integrity.vault_id");
}

#[test]
fn replay_applies_records_in_order() {
    let first = record(
        2,
        1,
        vec![VaultOp::AccountUpdated {
            account_id: backup_account_id(),
            patch: AccountRecordPatch { status: Some(AccountStatus::Active), ..Default::default() },
        }],
    );
    let second = record(
        3,
        2,
        vec![VaultOp::AccountUpdated {
            account_id: backup_account_id(),
            patch: AccountRecordPatch {
                display_identifier: Some("backup-renamed@example.test".into()),
                ..Default::default()
            },
        }],
    );
    let state = unifs_vault::replay(&base_snapshot(), &[first, second]).unwrap();
    assert_eq!(state.revision(), VaultRevision(3));
    assert_eq!(state.accounts().get(&backup_account_id()).unwrap().status, AccountStatus::Active);
    assert_eq!(
        state.accounts().get(&backup_account_id()).unwrap().display_identifier,
        "backup-renamed@example.test"
    );
}

#[test]
fn replay_of_an_empty_log_returns_the_snapshot_state() {
    let state = unifs_vault::replay(&base_snapshot(), &[]).unwrap();
    let expected = VaultState::from_snapshot(base_snapshot()).unwrap().to_snapshot_payload(now());
    assert_eq!(state.revision(), VaultRevision(1));
    assert_eq!(state.to_snapshot_payload(now()), expected);
}

#[test]
fn replay_rejects_records_out_of_order() {
    let first = record(3, 2, vec![VaultOp::AccountRemoved { account_id: backup_account_id() }]);
    let second = record(2, 1, vec![VaultOp::AccountRemoved { account_id: backup_account_id() }]);
    let error = unifs_vault::replay(&base_snapshot(), &[first, second]).unwrap_err();
    assert_eq!(error.code(), "vault.revision.out_of_order");
}

#[test]
fn revision_overflow_is_reported() {
    let mut snapshot = base_snapshot();
    snapshot.revision = VaultRevision(u64::MAX);
    let state = VaultState::from_snapshot(snapshot).unwrap();
    let error = state
        .apply_change_record(&record(
            1,
            0,
            vec![VaultOp::AccountRemoved { account_id: backup_account_id() }],
        ))
        .unwrap_err();
    assert_eq!(error.code(), "vault.revision.overflow");
}

#[test]
fn a_touched_account_removed_later_in_the_record_is_skipped_at_validation() {
    let state = apply(
        base_state(),
        vec![
            VaultOp::AccountUpdated {
                account_id: backup_account_id(),
                patch: AccountRecordPatch {
                    status: Some(AccountStatus::Active),
                    ..Default::default()
                },
            },
            VaultOp::AccountRemoved { account_id: backup_account_id() },
        ],
    )
    .unwrap();
    assert!(!state.accounts().contains_key(&backup_account_id()));
}

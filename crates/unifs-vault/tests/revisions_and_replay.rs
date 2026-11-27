#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use support::*;

use uuid::Uuid;

use unifs_types::{
    AccountRecordPatch, AccountStatus, ErrorKind, NodeId, NodeRecordPatch, VaultId, VaultOp,
    VaultRevision,
};

use unifs_vault::{replay, VaultState};

fn base_state() -> VaultState {
    VaultState::from_snapshot(base_snapshot()).unwrap()
}

fn apply(state: VaultState, operations: Vec<VaultOp>) -> VaultState {
    let current = state.revision().0;
    state.apply_change_record(&record(current + 1, current, operations)).unwrap()
}

#[test]
fn a_revision_gap_is_a_conflict() {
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
fn a_stale_revision_is_a_conflict() {
    let error = base_state()
        .apply_change_record(&record(
            1,
            0,
            vec![VaultOp::AccountRemoved { account_id: backup_account_id() }],
        ))
        .unwrap_err();
    assert_eq!(error.code(), "vault.revision.out_of_order");
    assert_eq!(error.stable_kind(), ErrorKind::Conflict);
}

#[test]
fn a_duplicate_revision_is_a_conflict() {
    let state = base_state();
    let change = record(2, 1, vec![VaultOp::AccountRemoved { account_id: backup_account_id() }]);
    let state = state.apply_change_record(&change).unwrap();
    let error = state.apply_change_record(&change).unwrap_err();
    assert_eq!(error.code(), "vault.revision.out_of_order");
}

#[test]
fn a_base_mismatch_is_reported_when_the_revision_is_correct() {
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
fn shape_is_checked_before_revision_rules() {
    let error = base_state().apply_change_record(&record(9, 8, vec![])).unwrap_err();
    assert_eq!(error.code(), "types.validate.change_record.operations");
}

#[test]
fn base_must_be_below_revision_in_shape() {
    let error = base_state()
        .apply_change_record(&record(
            1,
            1,
            vec![VaultOp::AccountRemoved { account_id: backup_account_id() }],
        ))
        .unwrap_err();
    assert_eq!(error.code(), "types.validate.change_record.base_revision");
}

#[test]
fn vault_identity_is_checked_before_revisions() {
    let mut change =
        record(9, 8, vec![VaultOp::AccountRemoved { account_id: backup_account_id() }]);
    change.vault_id = VaultId::from_uuid(Uuid::from_u128(2));
    let error = base_state().apply_change_record(&change).unwrap_err();
    assert_eq!(error.code(), "vault.integrity.vault_id");
}

#[test]
fn a_failed_record_leaves_the_original_state_unchanged() {
    let state = base_state();
    let before = state.to_snapshot_payload(now());
    let invalid = NodeId::from_uuid(Uuid::from_u128(800));
    let change = record(
        2,
        1,
        vec![
            VaultOp::AccountUpdated {
                account_id: backup_account_id(),
                patch: AccountRecordPatch {
                    status: Some(AccountStatus::Active),
                    ..Default::default()
                },
            },
            VaultOp::NodeUpdated {
                node_id: invalid,
                patch: NodeRecordPatch { name: Some("x".into()), ..Default::default() },
            },
        ],
    );
    let error = state.clone().apply_change_record(&change).unwrap_err();
    assert_eq!(error.code(), "vault.replay.node_missing");
    assert_eq!(state.to_snapshot_payload(now()), before);
}

#[test]
fn replay_applies_a_contiguous_mixed_log() {
    let first =
        record(2, 1, vec![VaultOp::NodeMoved { node_id: file_id(), new_parent_id: folder_id() }]);
    let second = record(
        3,
        2,
        vec![VaultOp::PartsSet {
            file_id: file_id(),
            parts: vec![part(file_id(), 0, secondary_account_id(), 5)],
        }],
    );
    let third = record(
        4,
        3,
        vec![VaultOp::ThumbnailSet { node_id: file_id(), inline_thumbnail: Some(vec![7]) }],
    );
    let state = replay(&base_snapshot(), &[first, second, third]).unwrap();
    assert_eq!(state.revision(), VaultRevision(4));
    assert_eq!(state.nodes().get(&file_id()).unwrap().parent_id, Some(folder_id()));
    assert_eq!(state.parts_for(file_id()).len(), 1);
    assert_eq!(
        state.nodes().get(&file_id()).unwrap().inline_thumbnail.as_deref(),
        Some([7].as_slice())
    );
}

#[test]
fn replay_rejects_a_gap_in_the_middle() {
    let first = record(2, 1, vec![VaultOp::AccountRemoved { account_id: backup_account_id() }]);
    let third = record(4, 3, vec![VaultOp::AccountRemoved { account_id: backup_account_id() }]);
    let error = replay(&base_snapshot(), &[first, third]).unwrap_err();
    assert_eq!(error.code(), "vault.revision.out_of_order");
}

#[test]
fn replay_rejects_a_duplicate_revision() {
    let change = record(2, 1, vec![VaultOp::AccountRemoved { account_id: backup_account_id() }]);
    let error = replay(&base_snapshot(), &[change.clone(), change]).unwrap_err();
    assert_eq!(error.code(), "vault.revision.out_of_order");
}

#[test]
fn the_last_revision_can_be_applied_but_not_exceeded() {
    let mut snapshot = base_snapshot();
    snapshot.revision = VaultRevision(u64::MAX - 1);
    let state = VaultState::from_snapshot(snapshot).unwrap();
    let state = apply(state, vec![VaultOp::AccountRemoved { account_id: backup_account_id() }]);
    assert_eq!(state.revision(), VaultRevision(u64::MAX));
    let error = state
        .apply_change_record(&record(
            1,
            0,
            vec![VaultOp::AccountRemoved { account_id: master_account_id() }],
        ))
        .unwrap_err();
    assert_eq!(error.code(), "vault.revision.overflow");
}

#[test]
fn the_snapshot_from_the_replayed_state_preserves_the_key_version() {
    let mut snapshot = base_snapshot();
    snapshot.vault_key_version = unifs_types::KeyVersion(4);
    let state = VaultState::from_snapshot(snapshot).unwrap();
    let state = apply(state, vec![VaultOp::AccountRemoved { account_id: backup_account_id() }]);
    let output = state.to_snapshot_payload(now());
    assert_eq!(output.vault_key_version, unifs_types::KeyVersion(4));
    assert_eq!(output.revision, VaultRevision(2));
}

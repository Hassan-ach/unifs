#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use support::*;

use uuid::Uuid;

use unifs_types::{
    DeviceId, ErrorKind, PendingVaultOpKind, PendingVaultOpSummary, RotationScope, VaultOp,
};

use unifs_vault::{Error, VaultState};

fn base_state() -> VaultState {
    VaultState::from_snapshot(base_snapshot()).unwrap()
}

fn apply(state: VaultState, operations: Vec<VaultOp>) -> Result<VaultState, Error> {
    let current = state.revision().0;
    state.apply_change_record(&record(current + 1, current, operations))
}

fn summary(id: u128, kind: PendingVaultOpKind, device: DeviceId) -> PendingVaultOpSummary {
    PendingVaultOpSummary {
        op_id: Uuid::from_u128(id),
        kind,
        started_by_device: device,
        started_at: now(),
        subject_account_id: None,
        note: None,
    }
}

fn state_with_every_kind() -> VaultState {
    apply(
        base_state(),
        vec![
            VaultOp::PendingOpSet {
                summary: summary(900, PendingVaultOpKind::VaultKeyRotation, device_id()),
            },
            VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id: device_id() },
            VaultOp::PendingOpSet {
                summary: summary(901, PendingVaultOpKind::RecoverySetReplacement, device_id()),
            },
            VaultOp::PendingOpSet {
                summary: summary(902, PendingVaultOpKind::MasterAccountMove, device_id()),
            },
        ],
    )
    .unwrap()
}

#[test]
fn summary_counts_every_kind_and_the_total() {
    let state = state_with_every_kind();
    let summary = state.pending_summary(device_id());
    assert_eq!(summary.total(), 4);
    assert_eq!(summary.migrations(), 1);
    assert_eq!(summary.vault_key_rotations(), 1);
    assert_eq!(summary.recovery_set_replacements(), 1);
    assert_eq!(summary.master_account_moves(), 1);
    assert!(!summary.other_device_pending());
}

#[test]
fn another_device_sees_other_pending_work() {
    let state = state_with_every_kind();
    let other = DeviceId::from_uuid(Uuid::from_u128(999));
    let summary = state.pending_summary(other);
    assert_eq!(summary.total(), 4);
    assert!(summary.other_device_pending());
}

#[test]
fn own_pending_work_does_not_block_rotation() {
    let state = state_with_every_kind();
    assert!(state.rotation_guard(device_id()).is_ok());
}

#[test]
fn another_devices_pending_work_blocks_rotation() {
    let state = state_with_every_kind();
    let other = DeviceId::from_uuid(Uuid::from_u128(999));
    let error = state.rotation_guard(other).unwrap_err();
    assert_eq!(error.code(), "vault.pending.rotation_blocked");
    assert_eq!(error.stable_kind(), ErrorKind::Conflict);
}

#[test]
fn an_empty_pending_set_allows_rotation() {
    let state =
        apply(base_state(), vec![VaultOp::PendingOpCleared { op_id: pending_op_id() }]).unwrap();
    let summary = state.pending_summary(device_id());
    assert_eq!(summary.total(), 0);
    assert!(!summary.other_device_pending());
    assert!(state.rotation_guard(device_id()).is_ok());
}

#[test]
fn a_single_foreign_pending_operation_blocks_rotation() {
    let other = DeviceId::from_uuid(Uuid::from_u128(999));
    let state = apply(
        base_state(),
        vec![
            VaultOp::PendingOpCleared { op_id: pending_op_id() },
            VaultOp::PendingOpSet { summary: summary(910, PendingVaultOpKind::Migration, other) },
        ],
    )
    .unwrap();
    assert!(state.rotation_guard(device_id()).is_err());
    assert!(state.rotation_guard(other).is_ok());
}

#[test]
fn summary_is_consistent_with_the_pending_map() {
    let state = state_with_every_kind();
    let summary = state.pending_summary(device_id());
    assert_eq!(
        summary.total(),
        summary.migrations()
            + summary.vault_key_rotations()
            + summary.recovery_set_replacements()
            + summary.master_account_moves()
    );
}

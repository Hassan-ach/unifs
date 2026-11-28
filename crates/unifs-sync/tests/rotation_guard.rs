#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use unifs_sync::{rotation_guard, rotation_pause_required, rotation_phase, RotationPhase};
use unifs_types::{ErrorKind, PendingVaultOpKind};

use support::{device, folder, pending_op, state, state_with_pending};

fn base_nodes() -> Vec<unifs_types::NodeRecord> {
    vec![folder(1, None, "root"), folder(10, Some(1), "docs")]
}

#[test]
fn no_pending_operation_allows_a_rotation() {
    let state = state(base_nodes());
    assert!(rotation_guard(&state, device(200), false).is_ok());
    assert_eq!(rotation_phase(&state, device(200)), RotationPhase::Idle);
    assert!(!rotation_pause_required(&state, device(200)));
}

#[test]
fn the_requester_own_pending_operation_does_not_block() {
    let pending = vec![pending_op(300, PendingVaultOpKind::Migration, 200)];
    let state = state_with_pending(base_nodes(), pending);
    assert!(rotation_guard(&state, device(200), false).is_ok());
}

#[test]
fn another_device_pending_operation_blocks() {
    let pending = vec![pending_op(300, PendingVaultOpKind::Migration, 201)];
    let state = state_with_pending(base_nodes(), pending);
    let error = rotation_guard(&state, device(200), false).unwrap_err();
    assert_eq!(error.code(), "sync.rotation.other_device_pending");
    assert_eq!(error.stable_kind(), ErrorKind::Conflict);
}

#[test]
fn a_local_uncommitted_change_blocks_before_the_pending_check() {
    let pending = vec![pending_op(300, PendingVaultOpKind::Migration, 201)];
    let state = state_with_pending(base_nodes(), pending);
    let error = rotation_guard(&state, device(200), true).unwrap_err();
    assert_eq!(error.code(), "sync.rotation.local_pending");
    assert_eq!(error.stable_kind(), ErrorKind::Conflict);
}

#[test]
fn a_rotation_started_by_the_requester_is_owned_by_self() {
    let pending = vec![pending_op(300, PendingVaultOpKind::VaultKeyRotation, 200)];
    let state = state_with_pending(base_nodes(), pending);
    assert_eq!(rotation_phase(&state, device(200)), RotationPhase::OpenBySelf);
    assert!(!rotation_pause_required(&state, device(200)));
    assert!(rotation_guard(&state, device(200), false).is_ok());
}

#[test]
fn a_rotation_started_by_another_device_requires_a_pause() {
    let pending = vec![pending_op(300, PendingVaultOpKind::VaultKeyRotation, 201)];
    let state = state_with_pending(base_nodes(), pending);
    assert_eq!(rotation_phase(&state, device(200)), RotationPhase::OpenByOther);
    assert!(rotation_pause_required(&state, device(200)));
    let error = rotation_guard(&state, device(200), false).unwrap_err();
    assert_eq!(error.code(), "sync.rotation.other_device_pending");
}

#[test]
fn mixed_pending_operations_block_the_rotation() {
    let pending = vec![
        pending_op(300, PendingVaultOpKind::Migration, 200),
        pending_op(301, PendingVaultOpKind::MasterAccountMove, 202),
    ];
    let state = state_with_pending(base_nodes(), pending);
    assert!(rotation_guard(&state, device(200), false).is_err());
}

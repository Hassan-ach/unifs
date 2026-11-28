#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use support::*;

use uuid::Uuid;

use unifs_types::{
    AccountId, EncryptionMode, PendingVaultOpKind, PendingVaultOpSummary, RotationScope,
    StorageConfigPatch, VaultOp,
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

fn pending(id: u128, kind: PendingVaultOpKind) -> PendingVaultOpSummary {
    PendingVaultOpSummary {
        op_id: Uuid::from_u128(id),
        kind,
        started_by_device: device_id(),
        started_at: now(),
        subject_account_id: None,
        note: None,
    }
}

#[test]
fn parts_set_replaces_every_part_for_the_file() {
    let replacement = vec![
        part(file_id(), 0, secondary_account_id(), 10),
        part(file_id(), 1, secondary_account_id(), 10),
    ];
    let state = apply(
        base_state(),
        vec![VaultOp::PartsSet { file_id: file_id(), parts: replacement.clone() }],
    )
    .unwrap();
    let parts = state.parts_for(file_id());
    assert_eq!(parts.len(), 2);
    assert_eq!(parts.first().unwrap().byte_length, 10);
    assert_eq!(parts.get(1).unwrap().byte_offset, 10);
}

#[test]
fn parts_set_with_an_empty_list_clears_parts() {
    let state =
        apply(base_state(), vec![VaultOp::PartsSet { file_id: file_id(), parts: vec![] }]).unwrap();
    assert!(state.parts_for(file_id()).is_empty());
}

#[test]
fn parts_set_on_a_missing_file_is_rejected() {
    let missing = unifs_types::NodeId::from_uuid(Uuid::from_u128(600));
    let error = apply(base_state(), vec![VaultOp::PartsSet { file_id: missing, parts: vec![] }])
        .unwrap_err();
    assert_eq!(error.code(), "vault.replay.node_missing");
}

#[test]
fn parts_set_on_a_folder_is_rejected() {
    let error =
        apply(base_state(), vec![VaultOp::PartsSet { file_id: folder_id(), parts: vec![] }])
            .unwrap_err();
    assert_eq!(error.code(), "vault.replay.not_a_file");
}

#[test]
fn every_part_must_carry_the_set_file_id() {
    let foreign = part(deleting_file_id(), 0, secondary_account_id(), 4);
    let error =
        apply(base_state(), vec![VaultOp::PartsSet { file_id: file_id(), parts: vec![foreign] }])
            .unwrap_err();
    assert_eq!(error.code(), "vault.replay.part_file");
}

#[test]
fn part_indices_must_be_contiguous_in_the_set() {
    let parts = vec![
        part(file_id(), 0, secondary_account_id(), 4),
        part(file_id(), 2, secondary_account_id(), 4),
    ];
    let error =
        apply(base_state(), vec![VaultOp::PartsSet { file_id: file_id(), parts }]).unwrap_err();
    assert_eq!(error.code(), "vault.replay.part_index");
}

#[test]
fn duplicate_part_indices_are_rejected() {
    let parts = vec![
        part(file_id(), 0, secondary_account_id(), 4),
        part(file_id(), 0, secondary_account_id(), 4),
    ];
    let error =
        apply(base_state(), vec![VaultOp::PartsSet { file_id: file_id(), parts }]).unwrap_err();
    assert_eq!(error.code(), "vault.replay.part_index");
}

#[test]
fn parts_must_reference_a_known_account() {
    let unknown = AccountId::from_uuid(Uuid::from_u128(601));
    let parts = vec![part(file_id(), 0, unknown, 4)];
    let error =
        apply(base_state(), vec![VaultOp::PartsSet { file_id: file_id(), parts }]).unwrap_err();
    assert_eq!(error.code(), "vault.replay.account_missing");
}

#[test]
fn config_changed_applies_the_patch() {
    let patch = StorageConfigPatch {
        vault_format_version: None,
        encryption_default: Some(EncryptionMode::Encrypted),
        container_segment_size_bytes: Some(4096),
    };
    let state = apply(base_state(), vec![VaultOp::ConfigChanged { patch }]).unwrap();
    assert_eq!(state.storage_config().encryption_default, EncryptionMode::Encrypted);
    assert_eq!(state.storage_config().container_segment_size_bytes, 4096);
}

#[test]
fn config_may_restate_the_current_format_version() {
    let patch = StorageConfigPatch {
        vault_format_version: Some(unifs_types::VaultFormatVersion(1)),
        ..Default::default()
    };
    let state = apply(base_state(), vec![VaultOp::ConfigChanged { patch }]).unwrap();
    assert_eq!(state.format_version().0, 1);
}

#[test]
fn pending_op_set_inserts_and_replaces_by_operation_id() {
    let new_summary = pending(700, PendingVaultOpKind::RecoverySetReplacement);
    let state =
        apply(base_state(), vec![VaultOp::PendingOpSet { summary: new_summary.clone() }]).unwrap();
    assert_eq!(state.pending_ops().len(), 2);

    let mut replacement = new_summary;
    replacement.note = Some("replaced".into());
    let state = apply(state, vec![VaultOp::PendingOpSet { summary: replacement }]).unwrap();
    assert_eq!(state.pending_ops().len(), 2);
    assert_eq!(
        state.pending_ops().get(&Uuid::from_u128(700)).unwrap().note.as_deref(),
        Some("replaced")
    );
}

#[test]
fn pending_op_clear_removes_the_summary() {
    let state =
        apply(base_state(), vec![VaultOp::PendingOpCleared { op_id: pending_op_id() }]).unwrap();
    assert!(state.pending_ops().is_empty());
}

#[test]
fn pending_op_clear_of_an_absent_operation_is_rejected() {
    let missing = Uuid::from_u128(701);
    let error =
        apply(base_state(), vec![VaultOp::PendingOpCleared { op_id: missing }]).unwrap_err();
    assert_eq!(error.code(), "vault.replay.pending_missing");
}

#[test]
fn rotation_started_opens_a_rotation_when_the_pending_summary_exists() {
    let rotation = pending(702, PendingVaultOpKind::VaultKeyRotation);
    let state = apply(
        base_state(),
        vec![
            VaultOp::PendingOpSet { summary: rotation },
            VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id: device_id() },
        ],
    )
    .unwrap();
    assert_eq!(state.open_rotation(), Some(RotationScope::VaultKey));
}

#[test]
fn rotation_cannot_start_twice() {
    let rotation = pending(703, PendingVaultOpKind::VaultKeyRotation);
    let state = apply(
        base_state(),
        vec![
            VaultOp::PendingOpSet { summary: rotation },
            VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id: device_id() },
        ],
    )
    .unwrap();
    let error = apply(
        state,
        vec![VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id: device_id() }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.rotation_open");
}

#[test]
fn rotation_finished_closes_the_rotation_after_clearing_the_summary() {
    let rotation = pending(704, PendingVaultOpKind::VaultKeyRotation);
    let state = apply(
        base_state(),
        vec![
            VaultOp::PendingOpSet { summary: rotation },
            VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id: device_id() },
        ],
    )
    .unwrap();
    let state = apply(
        state,
        vec![
            VaultOp::RotationFinished { scope: RotationScope::VaultKey },
            VaultOp::PendingOpCleared { op_id: Uuid::from_u128(704) },
        ],
    )
    .unwrap();
    assert_eq!(state.open_rotation(), None);
    assert!(state.pending_ops().get(&Uuid::from_u128(704)).is_none());
}

#[test]
fn rotation_finished_without_a_start_is_rejected() {
    let error =
        apply(base_state(), vec![VaultOp::RotationFinished { scope: RotationScope::VaultKey }])
            .unwrap_err();
    assert_eq!(error.code(), "vault.replay.rotation_not_open");
}

#[test]
fn a_rotation_marker_requires_a_pending_rotation_summary() {
    let error = apply(
        base_state(),
        vec![VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id: device_id() }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.rotation_pending");
}

#[test]
fn a_pending_rotation_summary_requires_a_start_marker() {
    let error = apply(
        base_state(),
        vec![VaultOp::PendingOpSet { summary: pending(705, PendingVaultOpKind::VaultKeyRotation) }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.rotation_pending");
}

#[test]
fn a_finished_marker_leaves_no_pending_rotation_summary() {
    let rotation = pending(706, PendingVaultOpKind::VaultKeyRotation);
    let state = apply(
        base_state(),
        vec![
            VaultOp::PendingOpSet { summary: rotation },
            VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id: device_id() },
        ],
    )
    .unwrap();
    let error = apply(state, vec![VaultOp::RotationFinished { scope: RotationScope::VaultKey }])
        .unwrap_err();
    assert_eq!(error.code(), "vault.replay.rotation_pending");
}

#[test]
fn clearing_the_pending_rotation_while_open_is_rejected() {
    let rotation = pending(707, PendingVaultOpKind::VaultKeyRotation);
    let state = apply(
        base_state(),
        vec![
            VaultOp::PendingOpSet { summary: rotation },
            VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id: device_id() },
        ],
    )
    .unwrap();
    let error =
        apply(state, vec![VaultOp::PendingOpCleared { op_id: Uuid::from_u128(707) }]).unwrap_err();
    assert_eq!(error.code(), "vault.replay.rotation_pending");
}

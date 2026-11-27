#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use support::*;

use uuid::Uuid;

use unifs_types::{AccountId, ErrorKind, NodeId, PendingVaultOpKind, RotationScope, ValidateShape};

use unifs_vault::{decode_snapshot_payload, encode_snapshot_payload, VaultState};

fn state_from(snapshot: unifs_types::SnapshotPayload) -> Result<VaultState, unifs_vault::Error> {
    snapshot.validate_shape().unwrap();
    VaultState::from_snapshot(snapshot)
}

#[test]
fn snapshot_maps_are_built() {
    let state = state_from(base_snapshot()).unwrap();
    assert_eq!(state.vault_id(), vault_id());
    assert_eq!(state.revision(), unifs_types::VaultRevision(1));
    assert_eq!(state.root_id(), root_id());
    assert_eq!(state.accounts().len(), 3);
    assert_eq!(state.nodes().len(), 4);
    assert_eq!(state.vault_key_version(), unifs_types::KeyVersion(1));
    assert_eq!(state.parts().len(), 1);
    assert_eq!(state.parts_for(file_id()).len(), 1);
    assert!(state.parts_for(folder_id()).is_empty());
    assert_eq!(state.pending_ops().len(), 1);
    assert_eq!(state.open_rotation(), None);
    assert_eq!(state.storage_config().container_segment_size_bytes, 1_048_576);
}

#[test]
fn snapshot_output_is_canonically_sorted_and_round_trips() {
    let mut snapshot = base_snapshot();
    snapshot.accounts.reverse();
    snapshot.nodes.reverse();
    snapshot.parts.push(part(file_id(), 1, secondary_account_id(), 10));
    snapshot.parts.push(part(deleting_file_id(), 0, secondary_account_id(), 20));
    snapshot.parts.reverse();
    snapshot.pending_ops.push(unifs_types::PendingVaultOpSummary {
        op_id: Uuid::from_u128(301),
        kind: PendingVaultOpKind::MasterAccountMove,
        started_by_device: device_id(),
        started_at: now(),
        subject_account_id: Some(master_account_id()),
        note: None,
    });
    snapshot.pending_ops.reverse();

    let state = state_from(snapshot).unwrap();
    let output = state.to_snapshot_payload(now());
    output.validate_shape().unwrap();

    let account_ids: Vec<AccountId> =
        output.accounts.iter().map(|account| account.account_id).collect();
    let mut sorted_accounts = account_ids.clone();
    sorted_accounts.sort();
    assert_eq!(account_ids, sorted_accounts);

    let node_ids: Vec<NodeId> = output.nodes.iter().map(|node| node.node_id).collect();
    let mut sorted_nodes = node_ids.clone();
    sorted_nodes.sort();
    assert_eq!(node_ids, sorted_nodes);

    let pending: Vec<Uuid> = output.pending_ops.iter().map(|summary| summary.op_id).collect();
    let mut sorted_pending = pending.clone();
    sorted_pending.sort();
    assert_eq!(pending, sorted_pending);

    let mut part_keys: Vec<(NodeId, u32)> = output
        .parts
        .iter()
        .map(|part_record| (part_record.file_id, part_record.part_index.0))
        .collect();
    let mut sorted_parts = part_keys.clone();
    sorted_parts.sort();
    assert_eq!(part_keys, sorted_parts);
    part_keys.dedup();
    assert_eq!(part_keys.len(), 3);

    let bytes = encode_snapshot_payload(&output).unwrap();
    let decoded = decode_snapshot_payload(&bytes).unwrap();
    assert_eq!(decoded, output);
}

#[test]
fn duplicate_accounts_are_rejected() {
    let mut snapshot = base_snapshot();
    snapshot.accounts.push(master_account());
    let error = VaultState::from_snapshot(snapshot).unwrap_err();
    assert_eq!(error.code(), "types.validate.snapshot.accounts");
}

#[test]
fn duplicate_nodes_are_rejected() {
    let mut snapshot = base_snapshot();
    snapshot.nodes.push(folder(None, root_id(), "root"));
    let error = VaultState::from_snapshot(snapshot).unwrap_err();
    assert_eq!(error.code(), "types.validate.snapshot.nodes");
}

#[test]
fn duplicate_pending_operations_are_rejected() {
    let mut snapshot = base_snapshot();
    snapshot.pending_ops.push(snapshot.pending_ops.first().unwrap().clone());
    let error = VaultState::from_snapshot(snapshot).unwrap_err();
    assert_eq!(error.code(), "types.validate.snapshot.pending_ops");
}

#[test]
fn missing_parent_is_rejected() {
    let mut snapshot = base_snapshot();
    let docs = snapshot.nodes.iter_mut().find(|node| node.node_id == folder_id()).unwrap();
    docs.parent_id = Some(NodeId::from_uuid(Uuid::from_u128(999)));
    let error = state_from(snapshot).unwrap_err();
    assert_eq!(error.code(), "vault.replay.parent_missing");
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
}

#[test]
fn file_parent_is_rejected() {
    let mut snapshot = base_snapshot();
    let docs = snapshot.nodes.iter_mut().find(|node| node.node_id == folder_id()).unwrap();
    docs.parent_id = Some(file_id());
    let error = state_from(snapshot).unwrap_err();
    assert_eq!(error.code(), "vault.replay.parent_not_folder");
}

#[test]
fn parent_cycle_is_rejected() {
    let mut snapshot = base_snapshot();
    let first = NodeId::from_uuid(Uuid::from_u128(110));
    let second = NodeId::from_uuid(Uuid::from_u128(111));
    snapshot.nodes.push(folder(Some(second), first, "first"));
    snapshot.nodes.push(folder(Some(first), second, "second"));
    let error = state_from(snapshot).unwrap_err();
    assert_eq!(error.code(), "vault.replay.cycle");
}

#[test]
fn parts_must_belong_to_files() {
    let mut snapshot = base_snapshot();
    snapshot.parts.push(part(folder_id(), 0, secondary_account_id(), 4));
    let error = state_from(snapshot).unwrap_err();
    assert_eq!(error.code(), "vault.replay.not_a_file");
}

#[test]
fn part_indices_must_be_contiguous_from_zero() {
    let mut snapshot = base_snapshot();
    snapshot.parts.push(part(file_id(), 2, secondary_account_id(), 4));
    let error = state_from(snapshot).unwrap_err();
    assert_eq!(error.code(), "vault.replay.part_index");
}

#[test]
fn duplicate_part_indices_are_rejected() {
    let mut snapshot = base_snapshot();
    snapshot.parts.push(part(file_id(), 0, secondary_account_id(), 4));
    let error = state_from(snapshot).unwrap_err();
    assert_eq!(error.code(), "vault.replay.part_index");
}

#[test]
fn parts_must_reference_a_known_account() {
    let mut snapshot = base_snapshot();
    let unknown = AccountId::from_uuid(Uuid::from_u128(999));
    snapshot.parts.push(part(deleting_file_id(), 0, unknown, 4));
    let error = state_from(snapshot).unwrap_err();
    assert_eq!(error.code(), "vault.replay.account_missing");
}

#[test]
fn open_rotation_is_derived_from_pending_operations() {
    let mut snapshot = base_snapshot();
    let summary = snapshot.pending_ops.first_mut().unwrap();
    summary.kind = PendingVaultOpKind::VaultKeyRotation;
    let state = state_from(snapshot).unwrap();
    assert_eq!(state.open_rotation(), Some(RotationScope::VaultKey));
}

#[test]
fn state_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<VaultState>();
}

#[test]
fn debug_output_shows_counts_and_redacts_display_identifiers() {
    let state = state_from(base_snapshot()).unwrap();
    let debug = format!("{state:?}");
    assert!(debug.contains("VaultState"));
    assert!(debug.contains("accounts: 3"));
    assert!(!debug.contains("master@example.test"));
    assert!(!debug.contains("flagged.bin"));
}

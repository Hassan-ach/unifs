#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use unifs_sync::{rebase, RebaseConflictReason, RebasePlan};
use unifs_types::{
    AccountRecordPatch, NodeRecordPatch, RotationScope, StorageConfigPatch, VaultOp,
};

use support::{
    account_id, create_file, create_root_folder, delete_node, device, file, folder, move_node,
    node_id, part, pending_op, state, state_with_parts, update_name, winner,
};

fn plan(
    local: Vec<VaultOp>,
    remote: Vec<VaultOp>,
    nodes: Vec<unifs_types::NodeRecord>,
) -> RebasePlan {
    rebase(&local, &winner(remote), &state(nodes)).unwrap()
}

fn only_conflict(result: &RebasePlan) -> RebaseConflictReason {
    assert!(result.operations.is_empty());
    assert_eq!(result.conflicts.len(), 1);
    result.conflicts.first().unwrap().reason
}

fn tree() -> Vec<unifs_types::NodeRecord> {
    vec![folder(1, None, "root"), folder(10, Some(1), "docs"), folder(20, Some(1), "other")]
}

#[test]
fn a_two_sided_update_of_one_node_conflicts() {
    let result = plan(vec![update_name(30, "a.txt")], vec![update_name(30, "b.txt")], {
        let mut nodes = tree();
        nodes.push(file(30, Some(10), "old.txt"));
        nodes
    });
    assert_eq!(only_conflict(&result), RebaseConflictReason::SameNode);
}

#[test]
fn a_local_delete_of_a_node_the_winner_updated_conflicts() {
    let result = plan(vec![delete_node(30)], vec![update_name(30, "b.txt")], {
        let mut nodes = tree();
        nodes.push(file(30, Some(10), "old.txt"));
        nodes
    });
    assert_eq!(only_conflict(&result), RebaseConflictReason::SameNode);
}

#[test]
fn a_move_into_a_folder_the_winner_deleted_conflicts() {
    let result = plan(vec![move_node(30, 20)], vec![delete_node(20)], {
        let mut nodes = tree();
        nodes.retain(|node| node.node_id != node_id(20));
        nodes.push(file(30, Some(10), "a.txt"));
        nodes
    });
    assert_eq!(only_conflict(&result), RebaseConflictReason::MoveIntoDeletedFolder);
}

#[test]
fn a_move_into_an_absent_folder_conflicts() {
    let result = plan(vec![move_node(30, 99)], vec![update_name(40, "remote.txt")], {
        let mut nodes = tree();
        nodes.push(file(30, Some(10), "a.txt"));
        nodes.push(file(40, Some(10), "r.txt"));
        nodes
    });
    assert_eq!(only_conflict(&result), RebaseConflictReason::MissingParent);
}

#[test]
fn a_create_under_a_file_conflicts() {
    let result = plan(vec![create_file(30, 40, "a.txt")], vec![update_name(50, "r.txt")], {
        let mut nodes = tree();
        nodes.push(file(40, Some(10), "parent.bin"));
        nodes.push(file(50, Some(10), "r.txt"));
        nodes
    });
    assert_eq!(only_conflict(&result), RebaseConflictReason::ParentNotFolder);
}

#[test]
fn a_move_into_a_descendant_conflicts() {
    let nodes = vec![
        folder(1, None, "root"),
        folder(10, Some(1), "docs"),
        folder(20, Some(10), "nested"),
        file(50, Some(1), "r.txt"),
    ];
    let result = plan(vec![move_node(10, 20)], vec![update_name(50, "r2.txt")], nodes);
    assert_eq!(only_conflict(&result), RebaseConflictReason::Cycle);
}

#[test]
fn creating_another_root_conflicts() {
    let result = plan(vec![create_root_folder(50, "another")], vec![update_name(40, "r.txt")], {
        let mut nodes = tree();
        nodes.push(file(40, Some(10), "r.txt"));
        nodes
    });
    assert_eq!(only_conflict(&result), RebaseConflictReason::Root);
}

#[test]
fn an_update_of_an_absent_node_conflicts() {
    let result = plan(vec![update_name(99, "a.txt")], vec![update_name(40, "r.txt")], {
        let mut nodes = tree();
        nodes.push(file(40, Some(10), "r.txt"));
        nodes
    });
    assert_eq!(only_conflict(&result), RebaseConflictReason::NodeMissing);
}

#[test]
fn parts_on_a_folder_conflict() {
    let result = plan(
        vec![VaultOp::PartsSet { file_id: node_id(10), parts: Vec::new() }],
        vec![update_name(40, "r.txt")],
        {
            let mut nodes = tree();
            nodes.push(file(40, Some(10), "r.txt"));
            nodes
        },
    );
    assert_eq!(only_conflict(&result), RebaseConflictReason::NotAFile);
}

#[test]
fn deleting_a_non_empty_folder_conflicts() {
    let result = plan(vec![delete_node(10)], vec![update_name(40, "r.txt")], {
        let mut nodes = tree();
        nodes.push(file(40, Some(10), "r.txt"));
        nodes
    });
    assert_eq!(only_conflict(&result), RebaseConflictReason::FolderNotEmpty);
}

#[test]
fn an_update_of_an_absent_account_conflicts() {
    let result = plan(
        vec![VaultOp::AccountUpdated {
            account_id: account_id(99),
            patch: AccountRecordPatch {
                display_identifier: Some("x@example.test".to_owned()),
                ..Default::default()
            },
        }],
        vec![update_name(40, "r.txt")],
        {
            let mut nodes = tree();
            nodes.push(file(40, Some(10), "r.txt"));
            nodes
        },
    );
    assert_eq!(only_conflict(&result), RebaseConflictReason::AccountMissing);
}

#[test]
fn two_sided_account_updates_conflict() {
    let patch = || AccountRecordPatch {
        display_identifier: Some("x@example.test".to_owned()),
        ..Default::default()
    };
    let result = plan(
        vec![VaultOp::AccountUpdated { account_id: account_id(10), patch: patch() }],
        vec![VaultOp::AccountUpdated { account_id: account_id(10), patch: patch() }],
        tree(),
    );
    assert_eq!(only_conflict(&result), RebaseConflictReason::SameAccount);
}

#[test]
fn adding_an_existing_account_conflicts() {
    let result = plan(
        vec![VaultOp::AccountAdded { record: support::master_account() }],
        vec![update_name(40, "r.txt")],
        tree(),
    );
    assert_eq!(only_conflict(&result), RebaseConflictReason::AccountExists);
}

#[test]
fn overlapping_configuration_fields_conflict() {
    let local = VaultOp::ConfigChanged {
        patch: StorageConfigPatch {
            container_segment_size_bytes: Some(4096),
            ..Default::default()
        },
    };
    let remote = VaultOp::ConfigChanged {
        patch: StorageConfigPatch {
            container_segment_size_bytes: Some(8192),
            ..Default::default()
        },
    };
    let result = plan(vec![local], vec![remote], tree());
    assert_eq!(only_conflict(&result), RebaseConflictReason::ConfigField);
}

#[test]
fn disjoint_configuration_fields_merge() {
    let local = VaultOp::ConfigChanged {
        patch: StorageConfigPatch {
            container_segment_size_bytes: Some(4096),
            ..Default::default()
        },
    };
    let remote = VaultOp::ConfigChanged {
        patch: StorageConfigPatch {
            encryption_default: Some(unifs_types::EncryptionMode::Plain),
            ..Default::default()
        },
    };
    let result = plan(vec![local], vec![remote], tree());
    assert!(result.is_mergeable());
    assert_eq!(result.operations.len(), 1);
}

#[test]
fn removing_an_account_with_parts_conflicts() {
    let nodes = {
        let mut nodes = tree();
        nodes.push(file(40, Some(10), "a.txt"));
        nodes
    };
    let result = rebase(
        &[VaultOp::AccountRemoved { account_id: account_id(10) }],
        &winner(vec![update_name(50, "r.txt")]),
        &state_with_parts(nodes, vec![part(40, 10)]),
    )
    .unwrap();
    assert_eq!(only_conflict(&result), RebaseConflictReason::AccountInUse);
}

#[test]
fn two_writes_to_the_same_pending_operation_conflict() {
    let summary = pending_op(300, unifs_types::PendingVaultOpKind::Migration, 200);
    let local = VaultOp::PendingOpSet { summary: summary.clone() };
    let remote = VaultOp::PendingOpSet { summary };
    let result = plan(vec![local], vec![remote], tree());
    assert_eq!(only_conflict(&result), RebaseConflictReason::SamePending);
}

#[test]
fn clearing_an_absent_pending_operation_conflicts() {
    let local = VaultOp::PendingOpCleared {
        op_id: unifs_types::VaultId::parse_str(&support::uid(300)).unwrap().as_uuid(),
    };
    let result = plan(vec![local], vec![update_name(40, "r.txt")], tree());
    assert_eq!(only_conflict(&result), RebaseConflictReason::PendingMissing);
}

#[test]
fn disjoint_pending_operations_merge() {
    let local = VaultOp::PendingOpSet {
        summary: pending_op(300, unifs_types::PendingVaultOpKind::Migration, 200),
    };
    let remote = VaultOp::PendingOpSet {
        summary: pending_op(301, unifs_types::PendingVaultOpKind::VaultKeyRotation, 201),
    };
    let result = plan(vec![local], vec![remote], tree());
    assert!(result.is_mergeable());
}

#[test]
fn a_rotation_marker_conflicts() {
    let local = VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id: device(200) };
    let result = plan(vec![local], vec![update_name(40, "r.txt")], tree());
    assert_eq!(only_conflict(&result), RebaseConflictReason::Rotation);
}

#[test]
fn a_node_name_patch_that_is_not_a_rename_is_merged() {
    let local = VaultOp::NodeUpdated {
        node_id: node_id(40),
        patch: NodeRecordPatch {
            modified_at: Some(support::timestamp(1_700_000_100_000)),
            ..Default::default()
        },
    };
    let result = plan(vec![local], vec![update_name(50, "r.txt")], {
        let mut nodes = tree();
        nodes.push(file(40, Some(10), "a.txt"));
        nodes.push(file(50, Some(10), "r.txt"));
        nodes
    });
    assert!(result.is_mergeable());
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use unifs_sync::{rebase, RebaseConflictReason, RebasePlan};
use unifs_types::{AccountRecordPatch, AccountRole, NodeRecordPatch, RotationScope, VaultOp};

use support::{
    account_id, create_file, delete_node, device, file, folder, move_node, node_id, pending_op,
    state, state_with_pending, uid, update_name, winner,
};

fn plan(
    local: Vec<VaultOp>,
    remote: Vec<VaultOp>,
    nodes: Vec<unifs_types::NodeRecord>,
) -> RebasePlan {
    rebase(&local, &winner(remote), &state(nodes)).unwrap()
}

fn conflict(result: &RebasePlan) -> RebaseConflictReason {
    assert!(result.operations.is_empty());
    assert_eq!(result.conflicts.len(), 1);
    result.conflicts[0].reason
}

fn tree() -> Vec<unifs_types::NodeRecord> {
    vec![folder(1, None, "root"), folder(10, Some(1), "docs"), folder(20, Some(1), "other")]
}

fn pending_id(value: u128) -> unifs_types::VaultId {
    unifs_types::VaultId::parse_str(&uid(value)).unwrap()
}

#[test]
fn a_create_of_a_node_the_winner_created_conflicts() {
    let result =
        plan(vec![create_file(30, 10, "a.txt")], vec![create_file(30, 10, "b.txt")], tree());
    assert_eq!(conflict(&result), RebaseConflictReason::SameNode);
}

#[test]
fn a_create_of_an_existing_node_identity_conflicts() {
    let result = plan(vec![create_file(30, 10, "a.txt")], vec![update_name(40, "r.txt")], {
        let mut nodes = tree();
        nodes.push(file(30, Some(10), "existing.txt"));
        nodes.push(file(40, Some(10), "r.txt"));
        nodes
    });
    assert_eq!(conflict(&result), RebaseConflictReason::NodeExists);
}

#[test]
fn a_create_collision_that_cannot_be_suffixed_conflicts() {
    let long = "a".repeat(255);
    let result = plan(vec![create_file(31, 10, &long)], vec![update_name(40, "r.txt")], {
        let mut nodes = tree();
        nodes.push(file(30, Some(10), &long));
        nodes.push(file(40, Some(10), "r.txt"));
        nodes
    });
    assert_eq!(conflict(&result), RebaseConflictReason::NameTooLong);
}

#[test]
fn a_rename_collision_that_cannot_be_suffixed_conflicts() {
    let long = "a".repeat(255);
    let result = plan(vec![update_name(31, &long)], vec![update_name(40, "r.txt")], {
        let mut nodes = tree();
        nodes.push(file(30, Some(10), &long));
        nodes.push(file(31, Some(10), "draft.txt"));
        nodes.push(file(40, Some(10), "r.txt"));
        nodes
    });
    assert_eq!(conflict(&result), RebaseConflictReason::NameTooLong);
}

#[test]
fn a_move_of_a_node_the_winner_moved_conflicts() {
    let result = plan(vec![move_node(30, 20)], vec![move_node(30, 20)], {
        let mut nodes = tree();
        nodes.push(file(30, Some(10), "a.txt"));
        nodes
    });
    assert_eq!(conflict(&result), RebaseConflictReason::SameNode);
}

#[test]
fn a_move_of_an_absent_node_conflicts() {
    let result = plan(vec![move_node(99, 10)], vec![update_name(40, "r.txt")], tree());
    assert_eq!(conflict(&result), RebaseConflictReason::NodeMissing);
}

#[test]
fn a_move_of_the_root_conflicts() {
    let result = plan(vec![move_node(1, 10)], vec![update_name(40, "r.txt")], {
        let mut nodes = tree();
        nodes.push(file(40, Some(10), "r.txt"));
        nodes
    });
    assert_eq!(conflict(&result), RebaseConflictReason::Root);
}

#[test]
fn a_delete_of_an_absent_node_conflicts() {
    let result = plan(vec![delete_node(99)], vec![update_name(40, "r.txt")], tree());
    assert_eq!(conflict(&result), RebaseConflictReason::NodeMissing);
}

#[test]
fn a_delete_of_the_root_conflicts() {
    let result = plan(vec![delete_node(1)], vec![update_name(40, "r.txt")], tree());
    assert_eq!(conflict(&result), RebaseConflictReason::Root);
}

#[test]
fn parts_on_a_file_the_winner_touched_conflict() {
    let result = plan(
        vec![VaultOp::PartsSet { file_id: node_id(30), parts: Vec::new() }],
        vec![VaultOp::PartsSet { file_id: node_id(30), parts: Vec::new() }],
        {
            let mut nodes = tree();
            nodes.push(file(30, Some(10), "a.txt"));
            nodes
        },
    );
    assert_eq!(conflict(&result), RebaseConflictReason::SameNode);
}

#[test]
fn parts_on_an_absent_file_conflict() {
    let result = plan(
        vec![VaultOp::PartsSet { file_id: node_id(99), parts: Vec::new() }],
        vec![update_name(40, "r.txt")],
        tree(),
    );
    assert_eq!(conflict(&result), RebaseConflictReason::NodeMissing);
}

#[test]
fn a_thumbnail_on_a_node_the_winner_touched_conflicts() {
    let result = plan(
        vec![VaultOp::ThumbnailSet { node_id: node_id(30), inline_thumbnail: None }],
        vec![VaultOp::ThumbnailSet { node_id: node_id(30), inline_thumbnail: None }],
        {
            let mut nodes = tree();
            nodes.push(file(30, Some(10), "a.txt"));
            nodes
        },
    );
    assert_eq!(conflict(&result), RebaseConflictReason::SameNode);
}

#[test]
fn a_thumbnail_on_an_absent_node_conflicts() {
    let result = plan(
        vec![VaultOp::ThumbnailSet { node_id: node_id(99), inline_thumbnail: None }],
        vec![update_name(40, "r.txt")],
        tree(),
    );
    assert_eq!(conflict(&result), RebaseConflictReason::NodeMissing);
}

#[test]
fn a_thumbnail_on_an_untouched_node_merges() {
    let result = plan(
        vec![VaultOp::ThumbnailSet { node_id: node_id(30), inline_thumbnail: None }],
        vec![update_name(40, "r.txt")],
        {
            let mut nodes = tree();
            nodes.push(file(30, Some(10), "a.txt"));
            nodes.push(file(40, Some(10), "r.txt"));
            nodes
        },
    );
    assert!(result.is_mergeable());
    assert_eq!(result.operations.len(), 1);
}

#[test]
fn adding_an_account_the_winner_added_conflicts() {
    let mut record = support::master_account();
    record.account_id = account_id(99);
    record.role = AccountRole::Secondary;
    let result = plan(
        vec![VaultOp::AccountAdded { record: record.clone() }],
        vec![VaultOp::AccountAdded { record }],
        tree(),
    );
    assert_eq!(conflict(&result), RebaseConflictReason::SameAccount);
}

#[test]
fn updating_an_account_the_winner_did_not_touch_merges() {
    let result = plan(
        vec![VaultOp::AccountUpdated {
            account_id: account_id(10),
            patch: AccountRecordPatch {
                display_identifier: Some("renamed@example.test".to_owned()),
                ..Default::default()
            },
        }],
        vec![update_name(40, "r.txt")],
        tree(),
    );
    assert!(result.is_mergeable());
}

#[test]
fn removing_an_account_the_winner_removed_conflicts() {
    let result = plan(
        vec![VaultOp::AccountRemoved { account_id: account_id(10) }],
        vec![VaultOp::AccountRemoved { account_id: account_id(10) }],
        tree(),
    );
    assert_eq!(conflict(&result), RebaseConflictReason::SameAccount);
}

#[test]
fn removing_an_absent_account_conflicts() {
    let result = plan(
        vec![VaultOp::AccountRemoved { account_id: account_id(99) }],
        vec![update_name(40, "r.txt")],
        tree(),
    );
    assert_eq!(conflict(&result), RebaseConflictReason::AccountMissing);
}

#[test]
fn removing_an_unused_account_merges() {
    let result = plan(
        vec![VaultOp::AccountRemoved { account_id: account_id(10) }],
        vec![update_name(40, "r.txt")],
        tree(),
    );
    assert!(result.is_mergeable());
}

#[test]
fn clearing_a_pending_operation_the_winner_cleared_conflicts() {
    let op_id = pending_id(300).as_uuid();
    let result = plan(
        vec![VaultOp::PendingOpCleared { op_id }],
        vec![VaultOp::PendingOpCleared { op_id }],
        tree(),
    );
    assert_eq!(conflict(&result), RebaseConflictReason::SamePending);
}

#[test]
fn clearing_a_pending_operation_present_in_the_state_merges() {
    let nodes = tree();
    let state = state_with_pending(
        nodes,
        vec![pending_op(300, unifs_types::PendingVaultOpKind::Migration, 200)],
    );
    let result = rebase(
        &[VaultOp::PendingOpCleared { op_id: pending_id(300).as_uuid() }],
        &winner(vec![update_name(40, "r.txt")]),
        &state,
    )
    .unwrap();
    assert!(result.is_mergeable());
}

#[test]
fn a_move_whose_name_cannot_be_suffixed_conflicts() {
    let long = "a".repeat(255);
    let result = plan(vec![move_node(30, 20)], vec![update_name(40, "r.txt")], {
        let mut nodes = tree();
        nodes.push(file(30, Some(10), &long));
        nodes.push(file(50, Some(20), &long));
        nodes.push(file(40, Some(10), "r.txt"));
        nodes
    });
    assert_eq!(conflict(&result), RebaseConflictReason::NameTooLong);
}

#[test]
fn parts_on_an_untouched_file_merge() {
    let result = plan(
        vec![VaultOp::PartsSet { file_id: node_id(30), parts: Vec::new() }],
        vec![update_name(40, "r.txt")],
        {
            let mut nodes = tree();
            nodes.push(file(30, Some(10), "a.txt"));
            nodes.push(file(40, Some(10), "r.txt"));
            nodes
        },
    );
    assert!(result.is_mergeable());
    assert_eq!(result.operations.len(), 1);
}

#[test]
fn adding_a_new_account_merges() {
    let mut record = support::master_account();
    record.account_id = account_id(99);
    record.role = AccountRole::Secondary;
    let result =
        plan(vec![VaultOp::AccountAdded { record }], vec![update_name(40, "r.txt")], tree());
    assert!(result.is_mergeable());
}

#[test]
fn overlapping_format_version_patches_conflict() {
    let local = VaultOp::ConfigChanged {
        patch: unifs_types::StorageConfigPatch {
            vault_format_version: Some(unifs_types::VaultFormatVersion(2)),
            ..Default::default()
        },
    };
    let remote = VaultOp::ConfigChanged {
        patch: unifs_types::StorageConfigPatch {
            vault_format_version: Some(unifs_types::VaultFormatVersion(3)),
            ..Default::default()
        },
    };
    let result = plan(vec![local], vec![remote], tree());
    assert_eq!(conflict(&result), RebaseConflictReason::ConfigField);
}

#[test]
fn a_winner_rotation_marker_does_not_change_disjoint_local_work() {
    let result = plan(
        vec![update_name(30, "local.txt")],
        vec![VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id: device(201) }],
        {
            let mut nodes = tree();
            nodes.push(file(30, Some(10), "a.txt"));
            nodes
        },
    );
    assert!(result.is_mergeable());
}

#[test]
fn a_finished_rotation_marker_conflicts() {
    let result = plan(
        vec![VaultOp::RotationFinished { scope: RotationScope::VaultKey }],
        vec![update_name(40, "r.txt")],
        tree(),
    );
    assert_eq!(conflict(&result), RebaseConflictReason::Rotation);
}

#[test]
fn a_node_update_of_a_thumbnail_patch_is_merged() {
    let result = plan(
        vec![VaultOp::NodeUpdated {
            node_id: node_id(30),
            patch: NodeRecordPatch { inline_thumbnail: Some(None), ..Default::default() },
        }],
        vec![update_name(40, "r.txt")],
        {
            let mut nodes = tree();
            nodes.push(file(30, Some(10), "a.txt"));
            nodes.push(file(40, Some(10), "r.txt"));
            nodes
        },
    );
    assert!(result.is_mergeable());
}

#[test]
fn a_rotation_started_by_another_device_still_only_conflicts_the_marker() {
    let local = vec![
        update_name(30, "local.txt"),
        VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id: device(200) },
    ];
    let result = plan(local, vec![update_name(40, "r.txt")], {
        let mut nodes = tree();
        nodes.push(file(30, Some(10), "a.txt"));
        nodes.push(file(40, Some(10), "r.txt"));
        nodes
    });
    assert_eq!(conflict(&result), RebaseConflictReason::Rotation);
}

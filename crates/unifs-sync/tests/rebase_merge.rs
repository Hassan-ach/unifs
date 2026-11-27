#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use unifs_sync::{rebase, RebasePlan};
use unifs_types::VaultOp;

use support::{
    create_file, create_folder, delete_node, file, folder, move_node, node_id, state, update_name,
    winner,
};

fn plan(
    local: Vec<VaultOp>,
    remote: Vec<VaultOp>,
    nodes: Vec<unifs_types::NodeRecord>,
) -> RebasePlan {
    rebase(&local, &winner(remote), &state(nodes)).unwrap()
}

fn created_name(operation: &VaultOp) -> String {
    match operation {
        VaultOp::NodeCreated { record } => record.name.clone(),
        other => panic!("expected a create, got {other:?}"),
    }
}

fn updated_name(operation: &VaultOp) -> String {
    match operation {
        VaultOp::NodeUpdated { patch, .. } => patch.name.clone().expect("name patch"),
        other => panic!("expected an update, got {other:?}"),
    }
}

#[test]
fn operations_on_different_nodes_merge_without_conflict() {
    let local = vec![create_file(30, 10, "local.txt"), delete_node(21)];
    let remote = vec![create_file(31, 20, "remote.txt")];
    let nodes = vec![
        folder(1, None, "root"),
        folder(10, Some(1), "a"),
        folder(20, Some(1), "b"),
        file(21, Some(20), "old.txt"),
    ];
    let result = plan(local.clone(), remote, nodes);
    assert!(result.is_mergeable());
    assert_eq!(result.operations, local);
    assert!(result.conflicts.is_empty());
}

#[test]
fn a_created_name_collision_gets_the_first_suffix() {
    let local = vec![create_file(30, 10, "report.txt")];
    let remote = vec![create_file(31, 10, "report.txt")];
    let nodes = vec![
        folder(1, None, "root"),
        folder(10, Some(1), "docs"),
        file(31, Some(10), "report.txt"),
    ];
    let result = plan(local, remote, nodes);
    assert!(result.is_mergeable());
    assert_eq!(created_name(&result.operations[0]), "report (2).txt");
}

#[test]
fn a_second_collision_gets_the_next_suffix() {
    let local = vec![create_file(30, 10, "report.txt")];
    let remote = vec![create_file(31, 10, "report.txt")];
    let nodes = vec![
        folder(1, None, "root"),
        folder(10, Some(1), "docs"),
        file(31, Some(10), "report.txt"),
        file(32, Some(10), "report (2).txt"),
    ];
    let result = plan(local, remote, nodes);
    assert_eq!(created_name(&result.operations[0]), "report (3).txt");
}

#[test]
fn a_rename_collision_gets_a_suffix_in_the_patch() {
    let local = vec![update_name(31, "report.txt")];
    let remote = vec![update_name(40, "remote.txt")];
    let nodes = vec![
        folder(1, None, "root"),
        folder(10, Some(1), "docs"),
        file(30, Some(10), "report.txt"),
        file(31, Some(10), "draft.txt"),
        file(40, Some(10), "remote.txt"),
    ];
    let result = plan(local, remote, nodes);
    assert!(result.is_mergeable());
    assert_eq!(updated_name(&result.operations[0]), "report (2).txt");
}

#[test]
fn a_move_into_a_colliding_name_emits_a_rename_then_the_move() {
    let local = vec![move_node(40, 20)];
    let remote = vec![update_name(50, "remote.txt")];
    let nodes = vec![
        folder(1, None, "root"),
        folder(10, Some(1), "a"),
        folder(20, Some(1), "b"),
        file(40, Some(10), "notes.txt"),
        file(41, Some(20), "notes.txt"),
        file(50, Some(20), "other.txt"),
    ];
    let result = plan(local, remote, nodes);
    assert!(result.is_mergeable());
    assert_eq!(result.operations.len(), 2);
    assert_eq!(updated_name(&result.operations[0]), "notes (2).txt");
    match &result.operations[1] {
        VaultOp::NodeMoved { node_id: moved, new_parent_id } => {
            assert_eq!(*moved, node_id(40));
            assert_eq!(*new_parent_id, node_id(20));
        }
        other => panic!("expected a move, got {other:?}"),
    }
}

#[test]
fn a_move_without_a_collision_is_kept_unchanged() {
    let local = vec![move_node(40, 20)];
    let remote = vec![update_name(50, "remote.txt")];
    let nodes = vec![
        folder(1, None, "root"),
        folder(10, Some(1), "a"),
        folder(20, Some(1), "b"),
        file(40, Some(10), "notes.txt"),
        file(50, Some(20), "other.txt"),
    ];
    let result = plan(local.clone(), remote, nodes);
    assert!(result.is_mergeable());
    assert_eq!(result.operations, local);
}

#[test]
fn two_local_creates_with_the_same_name_suffix_the_second() {
    let local = vec![create_folder(30, 10, "new"), create_folder(31, 10, "new")];
    let remote = vec![update_name(40, "remote.txt")];
    let nodes = vec![
        folder(1, None, "root"),
        folder(10, Some(1), "docs"),
        file(40, Some(10), "remote.txt"),
    ];
    let result = plan(local, remote, nodes);
    assert!(result.is_mergeable());
    assert_eq!(created_name(&result.operations[0]), "new");
    assert_eq!(created_name(&result.operations[1]), "new (2)");
}

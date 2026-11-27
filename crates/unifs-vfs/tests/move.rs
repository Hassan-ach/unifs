#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use support::{file, folder, id, root, ts};
use unifs_types::VaultOp;
use unifs_vfs::{Error, MoveRequest, Tree};

fn request(node_id: u128, new_parent_id: u128) -> MoveRequest {
    MoveRequest { node_id: id(node_id), new_parent_id: id(new_parent_id), modified_at: ts(2_000) }
}

fn tree() -> Tree {
    Tree::build(vec![
        root(),
        folder(id(2), Some(id(1)), "a"),
        folder(id(3), Some(id(1)), "b"),
        file(id(4), Some(id(2)), "notes.txt"),
        folder(id(5), Some(id(2)), "nested"),
    ])
    .unwrap()
}

#[test]
fn move_emits_node_moved_then_node_updated() {
    let tree = tree();
    let moved = tree.move_node(request(4, 3)).unwrap();
    assert_eq!(moved.node_id, id(4));
    assert_eq!(moved.old_parent_id, id(2));
    assert_eq!(moved.new_parent_id, id(3));
    assert_eq!(moved.ops.len(), 2);
    match &moved.ops[0] {
        VaultOp::NodeMoved { node_id, new_parent_id } => {
            assert_eq!(*node_id, id(4));
            assert_eq!(*new_parent_id, id(3));
        }
        other => panic!("unexpected op {other:?}"),
    }
    match &moved.ops[1] {
        VaultOp::NodeUpdated { node_id, patch } => {
            assert_eq!(*node_id, id(4));
            assert_eq!(patch.modified_at, Some(ts(2_000)));
            assert_eq!(patch.name, None);
        }
        other => panic!("unexpected op {other:?}"),
    }
}

#[test]
fn move_to_the_same_parent_is_a_noop() {
    let tree = tree();
    let moved = tree.move_node(request(4, 2)).unwrap();
    assert_eq!(moved.old_parent_id, id(2));
    assert_eq!(moved.new_parent_id, id(2));
    assert!(moved.ops.is_empty());
}

#[test]
fn move_into_self_is_rejected() {
    let tree = tree();
    assert_eq!(tree.move_node(request(2, 2)).unwrap_err(), Error::MoveIntoSelf);
}

#[test]
fn move_into_descendant_is_rejected() {
    let tree = tree();
    assert_eq!(tree.move_node(request(2, 5)).unwrap_err(), Error::MoveIntoDescendant);
}

#[test]
fn move_into_the_moved_node_directly_is_rejected_as_self() {
    let tree = tree();
    assert_eq!(tree.move_node(request(5, 5)).unwrap_err(), Error::MoveIntoSelf);
}

#[test]
fn move_file_into_itself_reports_self_before_parent_kind() {
    let tree = tree();
    assert_eq!(tree.move_node(request(4, 4)).unwrap_err(), Error::MoveIntoSelf);
}

#[test]
fn move_to_missing_parent_is_rejected() {
    let tree = tree();
    assert_eq!(tree.move_node(request(4, 99)).unwrap_err(), Error::NodeNotFound);
}

#[test]
fn move_of_missing_node_is_rejected() {
    let tree = tree();
    assert_eq!(tree.move_node(request(99, 1)).unwrap_err(), Error::NodeNotFound);
}

#[test]
fn move_under_a_file_is_rejected() {
    let tree = tree();
    assert_eq!(tree.move_node(request(5, 4)).unwrap_err(), Error::ParentNotFolder);
}

#[test]
fn move_of_root_is_rejected() {
    let tree = tree();
    assert_eq!(tree.move_node(request(1, 2)).unwrap_err(), Error::RootProtected);
}

#[test]
fn move_into_a_parent_with_the_same_child_name_is_rejected() {
    let tree = Tree::build(vec![
        root(),
        folder(id(2), Some(id(1)), "a"),
        folder(id(3), Some(id(1)), "b"),
        file(id(4), Some(id(2)), "notes.txt"),
        file(id(5), Some(id(3)), "notes.txt"),
    ])
    .unwrap();
    assert_eq!(tree.move_node(request(4, 3)).unwrap_err(), Error::DuplicateName);
}

#[test]
fn move_with_modification_before_creation_is_rejected() {
    let tree = tree();
    let request = MoveRequest { node_id: id(4), new_parent_id: id(3), modified_at: ts(999) };
    assert_eq!(tree.move_node(request).unwrap_err(), Error::TimestampBeforeCreation);
}

#[test]
fn move_with_out_of_range_timestamp_is_rejected() {
    let tree = tree();
    let request = MoveRequest { node_id: id(4), new_parent_id: id(3), modified_at: ts(-1) };
    assert_eq!(tree.move_node(request).unwrap_err(), Error::InvalidTimestamp);
}

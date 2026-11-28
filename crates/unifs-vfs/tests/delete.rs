#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use support::{file, folder, id, root};
use unifs_types::VaultOp;
use unifs_vfs::{Error, Tree};

fn tree() -> Tree {
    Tree::build(vec![
        root(),
        folder(id(2), Some(id(1)), "a"),
        folder(id(3), Some(id(2)), "b"),
        file(id(4), Some(id(3)), "c.txt"),
        file(id(5), Some(id(2)), "d.txt"),
        folder(id(6), Some(id(1)), "other"),
    ])
    .unwrap()
}

#[test]
fn delete_leaf_emits_one_node_deleted() {
    let tree = tree();
    let deleted = tree.delete_subtree(id(5)).unwrap();
    assert_eq!(deleted.root_id, id(5));
    assert_eq!(deleted.deleted, vec![id(5)]);
    assert_eq!(deleted.ops.len(), 1);
    match &deleted.ops[0] {
        VaultOp::NodeDeleted { node_id } => assert_eq!(*node_id, id(5)),
        other => panic!("unexpected op {other:?}"),
    }
}

#[test]
fn delete_subtree_emits_post_order() {
    let tree = tree();
    let deleted = tree.delete_subtree(id(2)).unwrap();
    assert_eq!(deleted.deleted, vec![id(4), id(3), id(5), id(2)]);
    assert_eq!(deleted.ops.len(), 4);
    for (op, expected) in deleted.ops.iter().zip(deleted.deleted.iter()) {
        match op {
            VaultOp::NodeDeleted { node_id } => assert_eq!(node_id, expected),
            other => panic!("unexpected op {other:?}"),
        }
    }
}

#[test]
fn delete_subtree_does_not_change_the_tree() {
    let tree = tree();
    let before: Vec<_> = tree.nodes().map(|node| node.node_id).collect();
    tree.delete_subtree(id(2)).unwrap();
    let after: Vec<_> = tree.nodes().map(|node| node.node_id).collect();
    assert_eq!(before, after);
}

#[test]
fn delete_of_root_is_rejected() {
    let tree = tree();
    assert_eq!(tree.delete_subtree(id(1)).unwrap_err(), Error::RootProtected);
}

#[test]
fn delete_of_missing_node_is_rejected() {
    let tree = tree();
    assert_eq!(tree.delete_subtree(id(99)).unwrap_err(), Error::NodeNotFound);
}

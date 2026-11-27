#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use support::{file, folder, id, root};
use unifs_types::NodeKind;
use unifs_vfs::{Error, Tree};

#[test]
fn empty_input_has_no_root() {
    assert_eq!(Tree::build(Vec::new()).unwrap_err(), Error::MissingRoot);
}

#[test]
fn single_root_builds() {
    let tree = Tree::build(vec![root()]).unwrap();
    assert_eq!(tree.root_id(), id(1));
    assert_eq!(tree.len(), 1);
    assert!(!tree.is_empty());
    assert_eq!(tree.node(id(1)).unwrap().name, "root");
}

#[test]
fn multiple_roots_are_rejected() {
    let records = vec![root(), folder(id(2), None, "other")];
    assert_eq!(Tree::build(records).unwrap_err(), Error::MultipleRoots);
}

#[test]
fn file_root_is_rejected() {
    let records = vec![file(id(1), None, "root")];
    assert_eq!(Tree::build(records).unwrap_err(), Error::RootNotFolder);
}

#[test]
fn duplicate_node_ids_are_rejected() {
    let records = vec![root(), folder(id(1), Some(id(1)), "again")];
    assert_eq!(Tree::build(records).unwrap_err(), Error::DuplicateNodeId);
}

#[test]
fn missing_parent_is_rejected() {
    let records = vec![root(), folder(id(2), Some(id(99)), "orphan")];
    assert_eq!(Tree::build(records).unwrap_err(), Error::MissingParent);
}

#[test]
fn detached_cycle_is_rejected() {
    let records = vec![root(), folder(id(2), Some(id(3)), "a"), folder(id(3), Some(id(2)), "b")];
    assert_eq!(Tree::build(records).unwrap_err(), Error::Cycle);
}

#[test]
fn duplicate_sibling_names_are_rejected() {
    let records =
        vec![root(), folder(id(2), Some(id(1)), "same"), folder(id(3), Some(id(1)), "same")];
    assert_eq!(Tree::build(records).unwrap_err(), Error::DuplicateSiblingName);
}

#[test]
fn same_name_under_different_parents_is_allowed() {
    let records = vec![
        root(),
        folder(id(2), Some(id(1)), "a"),
        folder(id(3), Some(id(1)), "b"),
        folder(id(4), Some(id(2)), "same"),
        folder(id(5), Some(id(3)), "same"),
    ];
    let tree = Tree::build(records).unwrap();
    assert_eq!(tree.len(), 5);
}

#[test]
fn invalid_record_is_rejected() {
    let records = vec![folder(id(1), None, "")];
    assert_eq!(Tree::build(records).unwrap_err(), Error::InvalidRecord);
}

#[test]
fn invalid_child_record_is_rejected() {
    let records = vec![root(), file(id(2), Some(id(1)), "")];
    assert_eq!(Tree::build(records).unwrap_err(), Error::InvalidRecord);
}

#[test]
fn nodes_iterate_in_identifier_order() {
    let records = vec![
        root(),
        folder(id(5), Some(id(1)), "e"),
        folder(id(2), Some(id(1)), "b"),
        folder(id(4), Some(id(1)), "d"),
        file(id(3), Some(id(1)), "c"),
    ];
    let tree = Tree::build(records).unwrap();
    let ids: Vec<_> = tree.nodes().map(|node| node.node_id).collect();
    assert_eq!(ids, vec![id(1), id(2), id(3), id(4), id(5)]);
}

#[test]
fn root_path_has_one_identifier_and_no_names() {
    let tree = Tree::build(vec![root()]).unwrap();
    assert_eq!(tree.path_ids(id(1)).unwrap(), vec![id(1)]);
    assert!(tree.path_names(id(1)).unwrap().is_empty());
}

#[test]
fn nested_paths_run_from_root_to_node() {
    let records = vec![
        root(),
        folder(id(2), Some(id(1)), "a"),
        folder(id(3), Some(id(2)), "b"),
        file(id(4), Some(id(3)), "c.txt"),
    ];
    let tree = Tree::build(records).unwrap();
    assert_eq!(tree.path_ids(id(4)).unwrap(), vec![id(1), id(2), id(3), id(4)]);
    assert_eq!(
        tree.path_names(id(4)).unwrap(),
        vec!["a".to_owned(), "b".to_owned(), "c.txt".to_owned()]
    );
}

#[test]
fn path_to_missing_node_is_rejected() {
    let tree = Tree::build(vec![root()]).unwrap();
    assert_eq!(tree.path_ids(id(42)).unwrap_err(), Error::NodeNotFound);
    assert_eq!(tree.path_names(id(42)).unwrap_err(), Error::NodeNotFound);
}

#[test]
fn invalid_shape_precedes_duplicate_identifier() {
    let records = vec![root(), folder(id(1), None, "")];
    assert_eq!(Tree::build(records).unwrap_err(), Error::InvalidRecord);
}

#[test]
fn missing_parent_precedes_duplicate_sibling_name() {
    let records = vec![
        root(),
        folder(id(2), Some(id(99)), "orphan"),
        folder(id(3), Some(id(1)), "same"),
        folder(id(4), Some(id(1)), "same"),
    ];
    assert_eq!(Tree::build(records).unwrap_err(), Error::MissingParent);
}

#[test]
fn cycle_precedes_duplicate_sibling_name() {
    let records = vec![
        root(),
        folder(id(2), Some(id(3)), "a"),
        folder(id(3), Some(id(2)), "b"),
        folder(id(4), Some(id(1)), "same"),
        folder(id(5), Some(id(1)), "same"),
    ];
    assert_eq!(Tree::build(records).unwrap_err(), Error::Cycle);
}

#[test]
fn child_kind_is_preserved() {
    let records = vec![root(), file(id(2), Some(id(1)), "c.txt")];
    let tree = Tree::build(records).unwrap();
    assert_eq!(tree.node(id(2)).unwrap().kind, NodeKind::File);
}

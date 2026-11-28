#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use support::{folder, id, root, ts};
use unifs_types::VaultOp;
use unifs_vfs::{Error, RenameRequest, Tree};

fn request(node_id: u128, name: &str) -> RenameRequest {
    RenameRequest { node_id: id(node_id), new_name: name.to_owned(), modified_at: ts(2_000) }
}

fn tree() -> Tree {
    Tree::build(vec![
        root(),
        folder(id(2), Some(id(1)), "docs"),
        folder(id(3), Some(id(1)), "media"),
    ])
    .unwrap()
}

#[test]
fn rename_emits_one_node_updated() {
    let tree = tree();
    let renamed = tree.rename(request(2, "documents")).unwrap();
    assert_eq!(renamed.node_id, id(2));
    assert_eq!(renamed.old_name, "docs");
    assert_eq!(renamed.new_name, "documents");
    assert_eq!(renamed.ops.len(), 1);
    match &renamed.ops[0] {
        VaultOp::NodeUpdated { node_id, patch } => {
            assert_eq!(*node_id, id(2));
            assert_eq!(patch.name.as_deref(), Some("documents"));
            assert_eq!(patch.modified_at, Some(ts(2_000)));
            assert_eq!(patch.mime_type, None);
            assert_eq!(patch.status, None);
        }
        other => panic!("unexpected op {other:?}"),
    }
}

#[test]
fn rename_to_the_same_name_is_a_noop() {
    let tree = tree();
    let renamed = tree.rename(request(2, "docs")).unwrap();
    assert_eq!(renamed.old_name, "docs");
    assert_eq!(renamed.new_name, "docs");
    assert!(renamed.ops.is_empty());
}

#[test]
fn rename_to_a_sibling_name_is_rejected() {
    let tree = tree();
    assert_eq!(tree.rename(request(2, "media")).unwrap_err(), Error::DuplicateName);
}

#[test]
fn rename_of_root_is_rejected() {
    let tree = tree();
    assert_eq!(tree.rename(request(1, "new-root")).unwrap_err(), Error::RootProtected);
}

#[test]
fn rename_of_missing_node_is_rejected() {
    let tree = tree();
    assert_eq!(tree.rename(request(99, "name")).unwrap_err(), Error::NodeNotFound);
}

#[test]
fn rename_to_an_invalid_name_is_rejected() {
    let tree = tree();
    assert_eq!(tree.rename(request(2, "")).unwrap_err(), Error::InvalidName);
}

#[test]
fn rename_with_modification_before_creation_is_rejected() {
    let tree = tree();
    let request =
        RenameRequest { node_id: id(2), new_name: "documents".to_owned(), modified_at: ts(999) };
    assert_eq!(tree.rename(request).unwrap_err(), Error::TimestampBeforeCreation);
}

#[test]
fn rename_with_out_of_range_timestamp_is_rejected() {
    let tree = tree();
    let request =
        RenameRequest { node_id: id(2), new_name: "documents".to_owned(), modified_at: ts(-1) };
    assert_eq!(tree.rename(request).unwrap_err(), Error::InvalidTimestamp);
}

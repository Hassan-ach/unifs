#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use support::{file, folder, id, root, ts};
use unifs_types::{EncryptionMode, KeyVersion, NodeKind, NodeStatus, VaultOp};
use unifs_vfs::{Error, NewFile, NewFolder, Tree};

fn new_folder(node_id: u128, parent_id: u128, name: &str) -> NewFolder {
    NewFolder {
        node_id: id(node_id),
        parent_id: id(parent_id),
        name: name.to_owned(),
        created_at: ts(1_000),
        modified_at: ts(1_000),
        encryption_mode: EncryptionMode::Plain,
        key_version: KeyVersion(1),
    }
}

fn new_file(node_id: u128, parent_id: u128, name: &str) -> NewFile {
    NewFile {
        node_id: id(node_id),
        parent_id: id(parent_id),
        name: name.to_owned(),
        created_at: ts(1_000),
        modified_at: ts(1_000),
        mime_type: "text/plain".to_owned(),
        size_bytes: Some(4),
        stored_size_bytes: Some(4),
        encryption_mode: EncryptionMode::Plain,
        key_version: KeyVersion(1),
        provider_hash: None,
        app_hash: None,
        status: NodeStatus::Complete,
        media_metadata: None,
    }
}

fn tree_with_folder() -> Tree {
    Tree::build(vec![root(), folder(id(2), Some(id(1)), "docs")]).unwrap()
}

#[test]
fn create_folder_emits_one_node_created() {
    let tree = Tree::build(vec![root()]).unwrap();
    let created = tree.create_folder(new_folder(2, 1, "docs")).unwrap();
    assert_eq!(created.node_id, id(2));
    assert_eq!(created.ops.len(), 1);
    match &created.ops[0] {
        VaultOp::NodeCreated { record } => {
            assert_eq!(record.node_id, id(2));
            assert_eq!(record.parent_id, Some(id(1)));
            assert_eq!(record.kind, NodeKind::Folder);
            assert_eq!(record.name, "docs");
            assert_eq!(record.status, NodeStatus::Complete);
            assert_eq!(record.mime_type, None);
            assert_eq!(record.size_bytes, None);
            assert_eq!(record.inline_thumbnail, None);
        }
        other => panic!("unexpected op {other:?}"),
    }
    assert_eq!(tree.len(), 1);
}

#[test]
fn create_file_emits_one_node_created() {
    let tree = Tree::build(vec![root()]).unwrap();
    let created = tree.create_file(new_file(2, 1, "notes.txt")).unwrap();
    assert_eq!(created.node_id, id(2));
    assert_eq!(created.ops.len(), 1);
    match &created.ops[0] {
        VaultOp::NodeCreated { record } => {
            assert_eq!(record.kind, NodeKind::File);
            assert_eq!(record.name, "notes.txt");
            assert_eq!(record.mime_type.as_deref(), Some("text/plain"));
            assert_eq!(record.size_bytes, Some(4));
            assert_eq!(record.stored_size_bytes, Some(4));
            assert_eq!(record.status, NodeStatus::Complete);
        }
        other => panic!("unexpected op {other:?}"),
    }
}

#[test]
fn pending_file_without_stored_size_is_accepted() {
    let tree = Tree::build(vec![root()]).unwrap();
    let request = NewFile {
        status: NodeStatus::Pending,
        stored_size_bytes: None,
        ..new_file(2, 1, "notes.txt")
    };
    assert!(tree.create_file(request).is_ok());
}

#[test]
fn create_under_missing_parent_is_rejected() {
    let tree = Tree::build(vec![root()]).unwrap();
    assert_eq!(tree.create_folder(new_folder(2, 99, "docs")).unwrap_err(), Error::NodeNotFound);
}

#[test]
fn create_under_file_is_rejected() {
    let tree = Tree::build(vec![root(), file(id(2), Some(id(1)), "notes.txt")]).unwrap();
    assert_eq!(tree.create_folder(new_folder(3, 2, "docs")).unwrap_err(), Error::ParentNotFolder);
}

#[test]
fn create_with_live_identifier_is_rejected() {
    let tree = Tree::build(vec![root()]).unwrap();
    assert_eq!(tree.create_folder(new_folder(1, 1, "again")).unwrap_err(), Error::NodeExists);
}

#[test]
fn create_with_duplicate_sibling_name_is_rejected() {
    let tree = tree_with_folder();
    assert_eq!(tree.create_folder(new_folder(3, 1, "docs")).unwrap_err(), Error::DuplicateName);
}

#[test]
fn create_with_invalid_name_is_rejected() {
    let tree = Tree::build(vec![root()]).unwrap();
    assert_eq!(tree.create_folder(new_folder(2, 1, "")).unwrap_err(), Error::InvalidName);
}

#[test]
fn create_file_without_mime_type_is_rejected() {
    let tree = Tree::build(vec![root()]).unwrap();
    let request = NewFile { mime_type: String::new(), ..new_file(2, 1, "notes.txt") };
    assert_eq!(tree.create_file(request).unwrap_err(), Error::InvalidNode);
}

#[test]
fn create_file_with_deleting_status_is_rejected() {
    let tree = Tree::build(vec![root()]).unwrap();
    let request = NewFile { status: NodeStatus::Deleting, ..new_file(2, 1, "notes.txt") };
    assert_eq!(tree.create_file(request).unwrap_err(), Error::InvalidNode);
}

#[test]
fn create_with_out_of_range_timestamp_is_rejected() {
    let tree = Tree::build(vec![root()]).unwrap();
    let request = NewFolder { created_at: ts(-1), ..new_folder(2, 1, "docs") };
    assert_eq!(tree.create_folder(request).unwrap_err(), Error::InvalidTimestamp);
}

#[test]
fn create_with_modification_before_creation_is_rejected() {
    let tree = Tree::build(vec![root()]).unwrap();
    let request =
        NewFolder { created_at: ts(2_000), modified_at: ts(1_000), ..new_folder(2, 1, "docs") };
    assert_eq!(tree.create_folder(request).unwrap_err(), Error::TimestampBeforeCreation);
}

mod support;

use support::{file, folder, id, root, ts};
use types::{EncryptionMode, ErrorKind, KeyVersion};
use vfs::{Error, MoveRequest, NewFolder, RenameRequest, Tree};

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

fn move_request(node_id: u128, new_parent_id: u128) -> MoveRequest {
    MoveRequest { node_id: id(node_id), new_parent_id: id(new_parent_id), modified_at: ts(2_000) }
}

fn rename_request(node_id: u128, name: &str) -> RenameRequest {
    RenameRequest { node_id: id(node_id), new_name: name.to_owned(), modified_at: ts(2_000) }
}

fn kind<T>(result: Result<T, Error>) -> Option<ErrorKind> {
    result.err().map(|error| error.kind())
}

#[test]
fn user_input_errors_are_user_actionable() -> Result<(), Error> {
    let tree = Tree::build(vec![
        root(),
        folder(id(2), Some(id(1)), "docs"),
        file(id(3), Some(id(1)), "notes.txt"),
    ])?;

    assert_eq!(
        kind(tree.create_folder(new_folder(9, 1, ""))),
        Some(ErrorKind::UserActionRequired),
        "empty folder name"
    );
    assert_eq!(
        kind(tree.rename(rename_request(2, ""))),
        Some(ErrorKind::UserActionRequired),
        "rename to empty name"
    );
    assert_eq!(
        kind(tree.delete_subtree(id(1))),
        Some(ErrorKind::UserActionRequired),
        "delete root"
    );
    assert_eq!(
        kind(tree.move_node(move_request(2, 2))),
        Some(ErrorKind::UserActionRequired),
        "move into self"
    );
    assert_eq!(
        kind(tree.move_node(move_request(2, 3))),
        Some(ErrorKind::UserActionRequired),
        "move under a file"
    );
    Ok(())
}

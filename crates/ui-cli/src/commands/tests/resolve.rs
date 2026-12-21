use std::path::PathBuf;
use std::time::Duration;

use protocol::{CommandResult, CoreHandle, RequestEvent};
use types::NodeId;
use uuid::Uuid;

use crate::backend;
use crate::commands::resolve::{
    resolve_file, resolve_file_path, resolve_folder_path, resolve_node_path,
};

use super::harness::{
    build_daemon_core, connect_and_unlock, next_test_dir, wait_for_command_terminal, TestCore,
};

const VAULT_PATH_HINT: &str =
    "Paths are relative to the vault root, not the current directory. Run 'unifs-cli folder list' to browse.";

fn create_folder(core: &CoreHandle, parent_id: NodeId, name: &str) -> NodeId {
    let handle = backend::submit_create_folder(core, parent_id, name.to_owned())
        .expect("create folder submit");
    let event =
        wait_for_command_terminal(&handle, Duration::from_secs(5)).expect("create folder event");
    match event {
        RequestEvent::Completed(CommandResult::FolderCreated { folder }) => folder.node_id,
        other => panic!("create folder failed: {other:?}"),
    }
}

fn upload_file(core: &CoreHandle, parent_id: NodeId, path: &std::path::Path) -> NodeId {
    let handle = backend::submit_upload_files(core, parent_id, vec![path.to_path_buf()])
        .expect("upload submit");
    let event = wait_for_command_terminal(&handle, Duration::from_secs(10)).expect("upload event");
    match event {
        RequestEvent::Completed(CommandResult::UploadCompleted { files }) => {
            files.first().map(|file| file.node_id).expect("uploaded file")
        }
        other => panic!("upload failed: {other:?}"),
    }
}

fn docs_tree() -> (TestCore, NodeId, PathBuf) {
    let data_dir = next_test_dir();
    let core = build_daemon_core(data_dir.clone());
    connect_and_unlock(&core, "test-password-123");
    let root_id = NodeId::from_uuid(Uuid::nil());
    let docs_id = create_folder(&core.core, root_id, "Docs");
    (core, docs_id, data_dir)
}

#[test]
fn resolves_file_and_folder_paths_inside_subfolders() {
    let (core, docs_id, data_dir) = docs_tree();
    let sub_id = create_folder(&core.core, docs_id, "Sub");
    let deep_id = create_folder(&core.core, sub_id, "Deep");

    let local_file = data_dir.join("nested.txt");
    std::fs::write(&local_file, b"nested").expect("write nested file");
    let file_id = upload_file(&core.core, docs_id, &local_file);

    assert_eq!(resolve_file_path(&core.core, "Docs/nested.txt").expect("file path"), file_id);
    assert_eq!(resolve_folder_path(&core.core, "Docs/Sub").expect("folder path"), sub_id);
    assert_eq!(resolve_folder_path(&core.core, "Docs/Sub/Deep").expect("deep path"), deep_id);
}

#[test]
fn reports_a_missing_leaf_with_the_full_path_and_vault_hint() {
    let (core, docs_id, _) = docs_tree();

    let error = resolve_file_path(&core.core, "Docs/missing.txt").expect_err("missing leaf");
    assert_eq!(
        error,
        format!("file 'Docs/missing.txt' does not exist in the vault\n{VAULT_PATH_HINT}")
    );

    let error = resolve_folder_path(&core.core, "Docs/missing-dir").expect_err("missing folder");
    assert_eq!(
        error,
        format!("folder 'Docs/missing-dir' does not exist in the vault\n{VAULT_PATH_HINT}")
    );

    let error = resolve_node_path(&core.core, "Docs/missing.txt").expect_err("missing node");
    assert_eq!(
        error,
        format!("node 'Docs/missing.txt' does not exist in the vault\n{VAULT_PATH_HINT}")
    );

    let error = resolve_file(&core.core, docs_id, "missing.txt").expect_err("direct missing file");
    assert_eq!(error, format!("file 'missing.txt' does not exist in the vault\n{VAULT_PATH_HINT}"));
}

#[test]
fn reports_a_nested_missing_leaf_with_the_full_path() {
    let (core, docs_id, _) = docs_tree();
    create_folder(&core.core, docs_id, "Sub");

    let error =
        resolve_file_path(&core.core, "Docs/Sub/missing.txt").expect_err("nested missing leaf");
    assert!(error.contains("file 'Docs/Sub/missing.txt' does not exist in the vault"));
    assert!(error.contains("Paths are relative to the vault root"));
}

#[test]
fn explains_a_missing_parent_path() {
    let (core, ..) = docs_tree();

    let error =
        resolve_file_path(&core.core, "Docs/missing-dir/file.txt").expect_err("missing parent");
    assert!(error
        .contains("cannot resolve parent path 'Docs/missing-dir' of 'Docs/missing-dir/file.txt'"));
    assert!(error.contains("The path does not exist in the vault"));
    assert!(error.contains("Paths are relative to the vault root"));
}

#[test]
fn explains_a_kind_mismatch_instead_of_a_missing_name() {
    let (core, _, data_dir) = docs_tree();
    let local_file = data_dir.join("random.bin");
    std::fs::write(&local_file, b"random").expect("write random file");
    upload_file(&core.core, NodeId::from_uuid(Uuid::nil()), &local_file);

    let error = resolve_file_path(&core.core, "Docs").expect_err("folder used as file");
    assert_eq!(error, "'Docs' is a folder, not a file");

    let error = resolve_folder_path(&core.core, "random.bin").expect_err("file used as folder");
    assert_eq!(error, "'random.bin' is a file, not a folder");
}

#[test]
fn rejects_malformed_paths() {
    let (core, ..) = docs_tree();

    for path in ["", "/Docs", "Docs/", "Docs//Sub", "Docs/./Sub", "Docs/../Sub"] {
        let error = resolve_folder_path(&core.core, path).expect_err("malformed path");
        assert_eq!(error, format!("invalid path '{path}'"));
    }
}

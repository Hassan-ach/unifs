#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use support::*;

use uuid::Uuid;

use types::{
    ErrorKind, MediaMetadata, NodeId, NodeKind, NodeRecordPatch, NodeStatus, VaultOp, VaultRevision,
};

use vault::{Error, VaultState};

fn base_state() -> VaultState {
    VaultState::from_snapshot(base_snapshot()).unwrap()
}

fn apply(state: VaultState, operations: Vec<VaultOp>) -> Result<VaultState, Error> {
    let revision = state.revision().0 + 1;
    let change = record(revision, state.revision().0, operations);
    state.apply_change_record(&change)
}

fn new_folder(id: NodeId, parent: NodeId, name: &str) -> types::NodeRecord {
    folder(Some(parent), id, name)
}

#[test]
fn node_created_adds_a_child() {
    let id = NodeId::from_uuid(Uuid::from_u128(500));
    let state = apply(
        base_state(),
        vec![VaultOp::NodeCreated { record: new_folder(id, root_id(), "media") }],
    )
    .unwrap();
    let node = state.nodes().get(&id).unwrap();
    assert_eq!(node.parent_id, Some(root_id()));
    assert_eq!(node.kind, NodeKind::Folder);
    assert_eq!(node.name, "media");
}

#[test]
fn duplicate_node_create_is_rejected() {
    let error = apply(
        base_state(),
        vec![VaultOp::NodeCreated { record: new_folder(root_id(), root_id(), "again") }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.node_exists");
}

#[test]
fn creating_a_sibling_with_an_existing_name_is_rejected() {
    let id = NodeId::from_uuid(Uuid::from_u128(511));
    let error = apply(
        base_state(),
        vec![VaultOp::NodeCreated { record: new_folder(id, root_id(), "docs") }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.name_exists");
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
}

#[test]
fn the_same_name_under_a_different_parent_is_allowed() {
    let id = NodeId::from_uuid(Uuid::from_u128(512));
    let state = apply(
        base_state(),
        vec![VaultOp::NodeCreated { record: new_folder(id, folder_id(), "docs") }],
    )
    .unwrap();
    assert_eq!(state.nodes().get(&id).unwrap().parent_id, Some(folder_id()));
    assert_eq!(state.nodes().get(&id).unwrap().name, "docs");
}

#[test]
fn creating_a_node_under_a_missing_parent_is_rejected() {
    let missing = NodeId::from_uuid(Uuid::from_u128(501));
    let id = NodeId::from_uuid(Uuid::from_u128(502));
    let error = apply(
        base_state(),
        vec![VaultOp::NodeCreated { record: new_folder(id, missing, "orphan") }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.parent_missing");
}

#[test]
fn a_file_cannot_be_a_parent() {
    let id = NodeId::from_uuid(Uuid::from_u128(503));
    let error = apply(
        base_state(),
        vec![VaultOp::NodeCreated { record: new_folder(id, file_id(), "bad") }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.parent_not_folder");
}

#[test]
fn creating_a_second_root_is_rejected() {
    let id = NodeId::from_uuid(Uuid::from_u128(504));
    let error =
        apply(base_state(), vec![VaultOp::NodeCreated { record: folder(None, id, "second-root") }])
            .unwrap_err();
    assert_eq!(error.code(), "vault.replay.root");
}

#[test]
fn node_updated_applies_every_patch_field() {
    let patch = NodeRecordPatch {
        name: Some("renamed.txt".into()),
        modified_at: Some(timestamp(NOW_MS + 1)),
        mime_type: Some(Some("text/markdown".into())),
        size_bytes: Some(Some(99)),
        stored_size_bytes: Some(Some(120)),
        encryption_mode: Some(types::EncryptionMode::Encrypted),
        key_version: Some(types::KeyVersion(2)),
        provider_hash: Some(None),
        app_hash: Some(None),
        status: Some(NodeStatus::Complete),
        media_metadata: Some(Some(MediaMetadata {
            width_pixels: Some(10),
            height_pixels: Some(20),
            duration_ms: None,
        })),
        inline_thumbnail: Some(Some(vec![9, 9])),
    };
    let state =
        apply(base_state(), vec![VaultOp::NodeUpdated { node_id: file_id(), patch }]).unwrap();
    let node = state.nodes().get(&file_id()).unwrap();
    assert_eq!(node.name, "renamed.txt");
    assert_eq!(node.mime_type.as_deref(), Some("text/markdown"));
    assert_eq!(node.size_bytes, Some(99));
    assert_eq!(node.stored_size_bytes, Some(120));
    assert_eq!(node.encryption_mode, types::EncryptionMode::Encrypted);
    assert_eq!(node.key_version, types::KeyVersion(2));
    assert_eq!(node.provider_hash, None);
    assert_eq!(node.app_hash, None);
    assert_eq!(node.media_metadata.as_ref().unwrap().width_pixels, Some(10));
    assert_eq!(node.inline_thumbnail.as_deref(), Some([9, 9].as_slice()));
}

#[test]
fn renaming_to_a_sibling_name_is_rejected() {
    let error = apply(
        base_state(),
        vec![VaultOp::NodeUpdated {
            node_id: file_id(),
            patch: NodeRecordPatch { name: Some("docs".into()), ..Default::default() },
        }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.name_exists");
}

#[test]
fn changing_the_encryption_mode_is_rejected() {
    let error = apply(
        base_state(),
        vec![VaultOp::NodeUpdated {
            node_id: file_id(),
            patch: NodeRecordPatch {
                encryption_mode: Some(types::EncryptionMode::Plain),
                ..Default::default()
            },
        }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.node_identity");
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
}

#[test]
fn changing_the_key_version_is_rejected() {
    let error = apply(
        base_state(),
        vec![VaultOp::NodeUpdated {
            node_id: file_id(),
            patch: NodeRecordPatch {
                key_version: Some(types::KeyVersion(3)),
                ..Default::default()
            },
        }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.node_identity");
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
}

#[test]
fn identical_identity_values_are_accepted() {
    let state = apply(
        base_state(),
        vec![VaultOp::NodeUpdated {
            node_id: file_id(),
            patch: NodeRecordPatch {
                encryption_mode: Some(types::EncryptionMode::Encrypted),
                key_version: Some(types::KeyVersion(2)),
                ..Default::default()
            },
        }],
    )
    .unwrap();
    let node = state.nodes().get(&file_id()).unwrap();
    assert_eq!(node.encryption_mode, types::EncryptionMode::Encrypted);
    assert_eq!(node.key_version, types::KeyVersion(2));
}

#[test]
fn a_patch_with_unchanged_identity_still_applies_other_fields() {
    let state = apply(
        base_state(),
        vec![VaultOp::NodeUpdated {
            node_id: file_id(),
            patch: NodeRecordPatch {
                name: Some("kept-identity.bin".into()),
                status: Some(NodeStatus::Complete),
                encryption_mode: Some(types::EncryptionMode::Encrypted),
                key_version: Some(types::KeyVersion(2)),
                ..Default::default()
            },
        }],
    )
    .unwrap();
    let node = state.nodes().get(&file_id()).unwrap();
    assert_eq!(node.name, "kept-identity.bin");
    assert_eq!(node.status, NodeStatus::Complete);
    assert_eq!(node.encryption_mode, types::EncryptionMode::Encrypted);
    assert_eq!(node.key_version, types::KeyVersion(2));
}

#[test]
fn node_update_of_an_absent_node_is_rejected() {
    let missing = NodeId::from_uuid(Uuid::from_u128(505));
    let error = apply(
        base_state(),
        vec![VaultOp::NodeUpdated {
            node_id: missing,
            patch: NodeRecordPatch { name: Some("x".into()), ..Default::default() },
        }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.node_missing");
}

#[test]
fn a_patch_that_breaks_the_node_record_is_rejected_at_record_end() {
    let error = apply(
        base_state(),
        vec![VaultOp::NodeUpdated {
            node_id: file_id(),
            patch: NodeRecordPatch {
                modified_at: Some(timestamp(NOW_MS - 1)),
                ..Default::default()
            },
        }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "types.validate.node.modified_at");
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
}

#[test]
fn a_folder_status_change_is_rejected_at_record_end() {
    let error = apply(
        base_state(),
        vec![VaultOp::NodeUpdated {
            node_id: folder_id(),
            patch: NodeRecordPatch { status: Some(NodeStatus::Deleting), ..Default::default() },
        }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "types.validate.node.status");
}

#[test]
fn node_moved_changes_the_parent() {
    let state = apply(
        base_state(),
        vec![VaultOp::NodeMoved { node_id: file_id(), new_parent_id: folder_id() }],
    )
    .unwrap();
    assert_eq!(state.nodes().get(&file_id()).unwrap().parent_id, Some(folder_id()));
}

#[test]
fn moving_a_node_into_a_folder_with_an_existing_name_is_rejected() {
    let blocker = NodeId::from_uuid(Uuid::from_u128(513));
    let error = apply(
        base_state(),
        vec![
            VaultOp::NodeCreated { record: new_folder(blocker, root_id(), "gone.txt") },
            VaultOp::NodeMoved { node_id: deleting_file_id(), new_parent_id: root_id() },
        ],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.name_exists");
}

#[test]
fn moving_a_node_to_its_current_parent_is_allowed() {
    let state = apply(
        base_state(),
        vec![VaultOp::NodeMoved { node_id: file_id(), new_parent_id: root_id() }],
    )
    .unwrap();
    assert_eq!(state.nodes().get(&file_id()).unwrap().parent_id, Some(root_id()));
}

#[test]
fn moving_a_node_into_itself_is_a_cycle() {
    let error = apply(
        base_state(),
        vec![VaultOp::NodeMoved { node_id: folder_id(), new_parent_id: folder_id() }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.cycle");
}

#[test]
fn moving_a_folder_into_its_descendant_is_a_cycle() {
    let child = NodeId::from_uuid(Uuid::from_u128(506));
    let error = apply(
        base_state(),
        vec![
            VaultOp::NodeCreated { record: new_folder(child, folder_id(), "child") },
            VaultOp::NodeMoved { node_id: folder_id(), new_parent_id: child },
        ],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.cycle");
}

#[test]
fn the_root_cannot_move() {
    let error = apply(
        base_state(),
        vec![VaultOp::NodeMoved { node_id: root_id(), new_parent_id: folder_id() }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.root");
}

#[test]
fn moving_under_a_missing_or_file_parent_is_rejected() {
    let missing = NodeId::from_uuid(Uuid::from_u128(507));
    let error = apply(
        base_state(),
        vec![VaultOp::NodeMoved { node_id: folder_id(), new_parent_id: missing }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.parent_missing");
    let error = apply(
        base_state(),
        vec![VaultOp::NodeMoved { node_id: folder_id(), new_parent_id: file_id() }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.parent_not_folder");
}

#[test]
fn moving_a_missing_node_is_rejected() {
    let missing = NodeId::from_uuid(Uuid::from_u128(508));
    let error = apply(
        base_state(),
        vec![VaultOp::NodeMoved { node_id: missing, new_parent_id: root_id() }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.node_missing");
}

#[test]
fn deleting_a_file_removes_its_parts() {
    let state = apply(base_state(), vec![VaultOp::NodeDeleted { node_id: file_id() }]).unwrap();
    assert!(!state.nodes().contains_key(&file_id()));
    assert!(state.parts_for(file_id()).is_empty());
}

#[test]
fn deleting_a_folder_with_children_is_rejected() {
    let error =
        apply(base_state(), vec![VaultOp::NodeDeleted { node_id: folder_id() }]).unwrap_err();
    assert_eq!(error.code(), "vault.replay.folder_not_empty");
}

#[test]
fn the_root_cannot_be_deleted() {
    let error = apply(base_state(), vec![VaultOp::NodeDeleted { node_id: root_id() }]).unwrap_err();
    assert_eq!(error.code(), "vault.replay.root");
}

#[test]
fn deleting_a_missing_node_is_rejected() {
    let missing = NodeId::from_uuid(Uuid::from_u128(509));
    let error = apply(base_state(), vec![VaultOp::NodeDeleted { node_id: missing }]).unwrap_err();
    assert_eq!(error.code(), "vault.replay.node_missing");
}

#[test]
fn thumbnail_set_and_clear() {
    let state = apply(
        base_state(),
        vec![VaultOp::ThumbnailSet { node_id: file_id(), inline_thumbnail: Some(vec![1, 2, 3]) }],
    )
    .unwrap();
    assert_eq!(
        state.nodes().get(&file_id()).unwrap().inline_thumbnail.as_deref(),
        Some([1, 2, 3].as_slice())
    );
    let state =
        apply(state, vec![VaultOp::ThumbnailSet { node_id: file_id(), inline_thumbnail: None }])
            .unwrap();
    assert_eq!(state.nodes().get(&file_id()).unwrap().inline_thumbnail, None);
    assert_eq!(state.revision(), VaultRevision(3));
}

#[test]
fn thumbnail_on_a_missing_node_is_rejected() {
    let missing = NodeId::from_uuid(Uuid::from_u128(510));
    let error = apply(
        base_state(),
        vec![VaultOp::ThumbnailSet { node_id: missing, inline_thumbnail: Some(vec![1]) }],
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.replay.node_missing");
}

#[test]
fn a_touched_node_deleted_later_in_the_record_is_skipped_at_validation() {
    let state = apply(
        base_state(),
        vec![
            VaultOp::NodeUpdated {
                node_id: file_id(),
                patch: NodeRecordPatch { name: Some("transient.bin".into()), ..Default::default() },
            },
            VaultOp::NodeDeleted { node_id: file_id() },
        ],
    )
    .unwrap();
    assert!(!state.nodes().contains_key(&file_id()));
    assert!(state.parts_for(file_id()).is_empty());
}

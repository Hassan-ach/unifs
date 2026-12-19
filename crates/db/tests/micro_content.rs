#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

mod fixtures;

use db::{ApplyOutcome, Database};
use types::{
    AccountRole, AccountStatus, EncryptionMode, NodeRecordPatch, NodeStatus, PendingVaultOpKind,
    PendingVaultOpSummary, RotationScope, StorageConfigPatch, VaultFormatVersion, VaultOp,
    VaultRevision,
};

use fixtures::{
    account_id, account_record, device_id, file_node, folder_node, node_id, part_record,
    plain_storage_config, request, vault_id, T0, T1,
};

fn initialized() -> Database {
    let mut database = Database::open_in_memory().unwrap();
    database.initialize_vault(vault_id(1), device_id(2), &plain_storage_config()).unwrap();
    database
}

fn commit(database: &mut Database, id: u128, op: &VaultOp) -> Result<ApplyOutcome, db::Error> {
    let revision = VaultRevision(database.local_revision().unwrap().0 + 1);
    database.commit_op(request(id), revision, op, T0)
}

fn commit_ok(database: &mut Database, id: u128, op: &VaultOp) -> ApplyOutcome {
    commit(database, id, op).unwrap()
}

fn tree(database: &mut Database) {
    let master = account_record(10, AccountRole::Master, AccountStatus::Active, "master");
    commit_ok(database, 200, &VaultOp::AccountAdded { record: master });
    commit_ok(database, 100, &VaultOp::NodeCreated { record: folder_node(1, None, "root") });
    commit_ok(
        database,
        101,
        &VaultOp::NodeCreated { record: file_node(5, Some(node_id(1)), "file.txt", 10) },
    );
}

#[test]
fn parts_set_replaces_the_previous_list() {
    let mut database = initialized();
    tree(&mut database);
    let first = vec![
        part_record(node_id(5), 0, 0, 4, account_id(10)),
        part_record(node_id(5), 1, 4, 6, account_id(10)),
    ];
    commit_ok(&mut database, 102, &VaultOp::PartsSet { file_id: node_id(5), parts: first });
    assert_eq!(database.parts(node_id(5)).unwrap().len(), 2);

    let second = vec![part_record(node_id(5), 0, 0, 10, account_id(10))];
    commit_ok(&mut database, 103, &VaultOp::PartsSet { file_id: node_id(5), parts: second });
    let stored = database.parts(node_id(5)).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].byte_length, 10);
}

#[test]
fn parts_set_rejects_invalid_shape_and_keeps_the_old_list() {
    let mut database = initialized();
    tree(&mut database);
    let valid = vec![part_record(node_id(5), 0, 0, 10, account_id(10))];
    commit_ok(&mut database, 102, &VaultOp::PartsSet { file_id: node_id(5), parts: valid });

    let cases = [
        vec![
            part_record(node_id(5), 0, 0, 4, account_id(10)),
            part_record(node_id(5), 2, 4, 6, account_id(10)),
        ],
        vec![
            part_record(node_id(5), 0, 1, 4, account_id(10)),
            part_record(node_id(5), 1, 5, 6, account_id(10)),
        ],
        vec![part_record(node_id(6), 0, 0, 10, account_id(10))],
        vec![part_record(node_id(5), 0, 0, 9, account_id(10))],
        vec![],
    ];
    for (index, parts) in cases.into_iter().enumerate() {
        let error = commit(
            &mut database,
            300 + index as u128,
            &VaultOp::PartsSet { file_id: node_id(5), parts },
        )
        .unwrap_err();
        assert_eq!(error.code(), "db.projection.parts_shape");
        assert_eq!(database.parts(node_id(5)).unwrap().len(), 1);
    }
}

#[test]
fn parts_set_requires_a_file_and_existing_account() {
    let mut database = initialized();
    tree(&mut database);
    commit_ok(
        &mut database,
        102,
        &VaultOp::NodeCreated { record: folder_node(6, Some(node_id(1)), "folder") },
    );
    let error = commit(
        &mut database,
        103,
        &VaultOp::PartsSet {
            file_id: node_id(6),
            parts: vec![part_record(node_id(6), 0, 0, 10, account_id(10))],
        },
    )
    .unwrap_err();
    assert_eq!(error.code(), "db.projection.not_a_file");

    let error = commit(
        &mut database,
        104,
        &VaultOp::PartsSet {
            file_id: node_id(5),
            parts: vec![part_record(node_id(5), 0, 0, 10, account_id(99))],
        },
    )
    .unwrap_err();
    assert_eq!(error.code(), "db.projection.account_missing");

    let error =
        commit(&mut database, 105, &VaultOp::PartsSet { file_id: node_id(99), parts: vec![] })
            .unwrap_err();
    assert_eq!(error.code(), "db.projection.node_missing");
}

#[test]
fn parts_may_be_empty_while_a_file_is_not_yet_complete() {
    let mut database = initialized();
    tree(&mut database);
    let mut pending = file_node(7, Some(node_id(1)), "pending.bin", 0);
    pending.status = NodeStatus::Pending;
    pending.stored_size_bytes = None;
    pending.size_bytes = Some(0);
    commit_ok(&mut database, 102, &VaultOp::NodeCreated { record: pending });
    commit_ok(&mut database, 103, &VaultOp::PartsSet { file_id: node_id(7), parts: vec![] });
    assert!(database.parts(node_id(7)).unwrap().is_empty());
}

#[test]
fn thumbnail_creation_and_update_return_cache_payloads() {
    let mut database = initialized();
    tree(&mut database);
    let mut node = file_node(8, Some(node_id(1)), "image.png", 4);
    node.inline_thumbnail = Some(vec![1, 2, 3]);
    let outcome = commit_ok(&mut database, 102, &VaultOp::NodeCreated { record: node });
    let asset = outcome.thumbnail.unwrap();
    assert_eq!(asset.node_id, node_id(8));
    assert_eq!(asset.bytes, vec![1, 2, 3]);
    assert_eq!(database.thumbnail_ref(node_id(8)).unwrap(), Some(asset.thumb_ref.clone()));

    let outcome = commit_ok(
        &mut database,
        103,
        &VaultOp::ThumbnailSet { node_id: node_id(8), inline_thumbnail: Some(vec![9]) },
    );
    assert_eq!(outcome.thumbnail.unwrap().bytes, vec![9]);
    assert_eq!(outcome.removed_thumbnail, None);

    let outcome = commit_ok(
        &mut database,
        104,
        &VaultOp::ThumbnailSet { node_id: node_id(8), inline_thumbnail: None },
    );
    assert_eq!(outcome.removed_thumbnail, Some(asset.thumb_ref));
    assert!(database.thumbnail_ref(node_id(8)).unwrap().is_none());
}

#[test]
fn thumbnail_update_patch_and_bounds() {
    let mut database = initialized();
    tree(&mut database);
    let outcome = commit_ok(
        &mut database,
        102,
        &VaultOp::NodeUpdated {
            node_id: node_id(5),
            patch: NodeRecordPatch {
                inline_thumbnail: Some(Some(vec![7, 7])),
                ..NodeRecordPatch::default()
            },
        },
    );
    assert_eq!(outcome.thumbnail.unwrap().bytes, vec![7, 7]);
    commit_ok(
        &mut database,
        103,
        &VaultOp::NodeUpdated {
            node_id: node_id(5),
            patch: NodeRecordPatch { inline_thumbnail: Some(None), ..NodeRecordPatch::default() },
        },
    );
    assert!(database.thumbnail_ref(node_id(5)).unwrap().is_none());

    let error = commit(
        &mut database,
        104,
        &VaultOp::ThumbnailSet { node_id: node_id(5), inline_thumbnail: Some(vec![0; 8193]) },
    )
    .unwrap_err();
    assert_eq!(error.code(), "db.thumbnail.too_large");

    let error = commit(
        &mut database,
        105,
        &VaultOp::ThumbnailSet { node_id: node_id(99), inline_thumbnail: Some(vec![1]) },
    )
    .unwrap_err();
    assert_eq!(error.code(), "db.projection.node_missing");
}

#[test]
fn config_changes_persist() {
    let mut database = initialized();
    commit_ok(
        &mut database,
        300,
        &VaultOp::ConfigChanged {
            patch: StorageConfigPatch {
                vault_format_version: Some(VaultFormatVersion(1)),
                encryption_default: Some(EncryptionMode::Encrypted),
                container_segment_size_bytes: Some(4096),
            },
        },
    );
    let config = database.storage_config().unwrap().unwrap();
    assert_eq!(config.vault_format_version, VaultFormatVersion(1));
    assert_eq!(config.encryption_default, EncryptionMode::Encrypted);
    assert_eq!(config.container_segment_size_bytes, 4096);
}

#[test]
fn config_change_requires_initialized_storage_configuration() {
    let mut database = Database::open_in_memory().unwrap();
    let error = database
        .commit_op(
            request(300),
            VaultRevision(1),
            &VaultOp::ConfigChanged {
                patch: StorageConfigPatch {
                    encryption_default: Some(EncryptionMode::Encrypted),
                    ..StorageConfigPatch::default()
                },
            },
            T0,
        )
        .unwrap_err();
    assert_eq!(error.code(), "db.meta.uninitialized");
}

#[test]
fn pending_operations_are_replaced_and_cleared() {
    let mut database = initialized();
    let first = PendingVaultOpSummary {
        op_id: request(50).as_uuid(),
        kind: PendingVaultOpKind::Migration,
        started_by_device: device_id(2),
        started_at: T0,
        subject_account_id: Some(account_id(10)),
        note: Some("first".to_owned()),
    };
    let second = PendingVaultOpSummary {
        op_id: request(51).as_uuid(),
        kind: PendingVaultOpKind::MasterAccountMove,
        started_by_device: device_id(2),
        started_at: T1,
        subject_account_id: None,
        note: None,
    };
    commit_ok(&mut database, 310, &VaultOp::PendingOpSet { summary: first.clone() });
    commit_ok(&mut database, 311, &VaultOp::PendingOpSet { summary: second.clone() });
    assert_eq!(database.pending_ops().unwrap().len(), 2);

    let mut replacement = first.clone();
    replacement.note = Some("replaced".to_owned());
    commit_ok(&mut database, 312, &VaultOp::PendingOpSet { summary: replacement });
    let pending = database.pending_ops().unwrap();
    assert_eq!(pending.len(), 2);
    let stored = pending.iter().find(|summary| summary.op_id == first.op_id).unwrap();
    assert_eq!(stored.note.as_deref(), Some("replaced"));

    commit_ok(&mut database, 313, &VaultOp::PendingOpCleared { op_id: first.op_id });
    assert_eq!(database.pending_ops().unwrap().len(), 1);
    commit_ok(&mut database, 314, &VaultOp::PendingOpCleared { op_id: first.op_id });
    assert_eq!(database.pending_ops().unwrap().len(), 1);
}

#[test]
fn rotation_marker_tracks_start_and_finish() {
    let mut database = initialized();
    commit_ok(
        &mut database,
        320,
        &VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id: device_id(2) },
    );
    let marker = database.rotation_marker().unwrap().unwrap();
    assert_eq!(marker.scope, RotationScope::VaultKey);
    assert_eq!(marker.device_id, device_id(2));
    assert_eq!(marker.started_at, T0);

    let error = commit(
        &mut database,
        321,
        &VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id: device_id(2) },
    )
    .unwrap_err();
    assert_eq!(error.code(), "db.projection.rotation_open");

    commit_ok(&mut database, 322, &VaultOp::RotationFinished { scope: RotationScope::VaultKey });
    assert!(database.rotation_marker().unwrap().is_none());

    let error =
        commit(&mut database, 323, &VaultOp::RotationFinished { scope: RotationScope::VaultKey })
            .unwrap_err();
    assert_eq!(error.code(), "db.projection.rotation_missing");
}

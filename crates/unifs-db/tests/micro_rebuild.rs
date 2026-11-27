#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod fixtures;

use unifs_db::{Database, JournalKind, JournalState};
use unifs_types::{AccountRole, AccountStatus, NodeRecordPatch, SnapshotPayload, VaultOp};

use fixtures::{
    account_id, account_record, change_record, device_id, file_node, folder_node, node_id,
    part_record, request, snapshot_payload, vault_id, T0, T1,
};

fn valid_snapshot() -> SnapshotPayload {
    let master = account_record(10, AccountRole::Master, AccountStatus::Active, "master");
    let secondary = account_record(11, AccountRole::Secondary, AccountStatus::Active, "second");
    let mut file = file_node(3, Some(node_id(2)), "file.txt", 4);
    file.inline_thumbnail = Some(vec![5, 6]);
    let nodes = vec![file, folder_node(1, None, "root"), folder_node(2, Some(node_id(1)), "docs")];
    snapshot_payload(
        vault_id(1),
        5,
        vec![master, secondary],
        nodes,
        vec![part_record(node_id(3), 0, 0, 4, account_id(11))],
    )
}

fn rebuilt() -> Database {
    let mut database = Database::open_in_memory().unwrap();
    database.rebuild(&valid_snapshot(), &[], device_id(2), T0).unwrap();
    database
}

#[test]
fn rebuild_loads_snapshot_rows_and_meta() {
    let database = rebuilt();
    assert_eq!(database.vault_id().unwrap(), Some(vault_id(1)));
    assert_eq!(database.device_id().unwrap(), Some(device_id(2)));
    assert_eq!(database.local_revision().unwrap().0, 5);
    assert_eq!(database.accounts().unwrap().len(), 2);
    assert_eq!(database.nodes().unwrap().len(), 3);
    assert_eq!(database.parts(node_id(3)).unwrap().len(), 1);
    assert_eq!(database.root_node().unwrap().unwrap().record.node_id, node_id(1));
    assert_eq!(database.children_of(node_id(1)).unwrap().len(), 1);
    assert_eq!(database.children_of(node_id(2)).unwrap().len(), 1);
    assert_eq!(database.search("docs", 10).unwrap().len(), 1);
    assert_eq!(database.search("file", 10).unwrap().len(), 1);

    let rebuild_entries = database.journal_entries(Some(JournalKind::Rebuild)).unwrap();
    assert_eq!(rebuild_entries.len(), 1);
    assert_eq!(rebuild_entries[0].state, JournalState::Applied);
    assert!(database.journal_entries(Some(JournalKind::VaultApply)).unwrap().is_empty());
}

#[test]
fn rebuild_returns_thumbnail_payloads() {
    let outcome = {
        let mut database = Database::open_in_memory().unwrap();
        database.rebuild(&valid_snapshot(), &[], device_id(2), T0).unwrap()
    };
    assert_eq!(outcome.applied_records, 0);
    assert_eq!(outcome.local_revision.0, 5);
    assert_eq!(outcome.thumbnails.len(), 1);
    let asset = &outcome.thumbnails[0];
    assert_eq!(asset.node_id, node_id(3));
    assert_eq!(asset.bytes, vec![5, 6]);
    assert!(asset.thumb_ref.starts_with("thumbs/"));
}

#[test]
fn repeated_rebuild_is_deterministic() {
    let mut database = rebuilt();
    let before = database.projection().unwrap();
    let first = database.rebuild(&valid_snapshot(), &[], device_id(2), T0).unwrap();
    let second = database.rebuild(&valid_snapshot(), &[], device_id(2), T0).unwrap();
    assert_eq!(database.projection().unwrap(), before);
    assert_eq!(first, second);
}

#[test]
fn rebuild_replays_change_records_and_matches_live_apply() {
    let snapshot = valid_snapshot();
    let record_six = change_record(
        vault_id(1),
        6,
        5,
        device_id(2),
        vec![VaultOp::NodeCreated { record: folder_node(20, Some(node_id(1)), "new") }],
    );
    let record_seven = change_record(
        vault_id(1),
        7,
        6,
        device_id(2),
        vec![
            VaultOp::NodeCreated { record: file_node(21, Some(node_id(20)), "added.bin", 4) },
            VaultOp::PartsSet {
                file_id: node_id(21),
                parts: vec![part_record(node_id(21), 0, 0, 4, account_id(11))],
            },
            VaultOp::ThumbnailSet { node_id: node_id(21), inline_thumbnail: Some(vec![7, 8]) },
        ],
    );
    let records = [record_six, record_seven];

    let mut rebuilt_database = Database::open_in_memory().unwrap();
    let rebuilt_outcome = rebuilt_database.rebuild(&snapshot, &records, device_id(2), T1).unwrap();
    assert_eq!(rebuilt_outcome.local_revision.0, 7);
    assert_eq!(rebuilt_outcome.applied_records, 2);
    assert_eq!(rebuilt_database.parts(node_id(21)).unwrap().len(), 1);
    assert!(rebuilt_database.thumbnail_ref(node_id(21)).unwrap().is_some());

    let mut live_database = Database::open_in_memory().unwrap();
    let live_snapshot = live_database.rebuild(&snapshot, &[], device_id(2), T1).unwrap();
    let mut live_thumbnails = live_snapshot.thumbnails;
    let six_outcomes = live_database.apply_change_record(&records[0], &[request(900)], T1).unwrap();
    let seven_outcomes = live_database
        .apply_change_record(&records[1], &[request(901), request(902), request(903)], T1)
        .unwrap();
    for outcome in six_outcomes.into_iter().chain(seven_outcomes) {
        if let Some(asset) = outcome.thumbnail {
            live_thumbnails.push(asset);
        }
    }
    live_thumbnails.sort_by_key(|asset| asset.node_id);
    assert_eq!(live_database.projection().unwrap(), rebuilt_database.projection().unwrap());
    assert_eq!(live_thumbnails, rebuilt_outcome.thumbnails);

    let apply_entries = rebuilt_database.journal_entries(Some(JournalKind::VaultApply)).unwrap();
    assert_eq!(apply_entries.len(), 4);
    assert!(apply_entries.iter().all(|entry| entry.state == JournalState::Applied));
}

#[test]
fn failed_rebuild_preserves_the_previous_projection() {
    let mut database = rebuilt();
    let before = database.projection().unwrap();

    let mut invalid = valid_snapshot();
    invalid.nodes.push(folder_node(99, Some(node_id(77)), "orphan"));
    let error = database.rebuild(&invalid, &[], device_id(2), T1).unwrap_err();
    assert_eq!(error.code(), "db.rebuild.snapshot_invalid");
    assert_eq!(database.projection().unwrap(), before);

    let gap = change_record(
        vault_id(1),
        7,
        6,
        device_id(2),
        vec![VaultOp::NodeCreated { record: folder_node(30, Some(node_id(1)), "gap") }],
    );
    let error = database.rebuild(&valid_snapshot(), &[gap], device_id(2), T1).unwrap_err();
    assert_eq!(error.code(), "db.rebuild.record_sequence");
    assert_eq!(database.projection().unwrap(), before);

    let error = database.rebuild(&valid_snapshot(), &[], device_id(3), T1).unwrap_err();
    assert_eq!(error.code(), "db.meta.device_mismatch");
    assert_eq!(database.projection().unwrap(), before);
}

#[test]
fn rebuild_rejects_records_from_another_vault() {
    let mut database = Database::open_in_memory().unwrap();
    let record = change_record(
        vault_id(9),
        6,
        5,
        device_id(2),
        vec![VaultOp::NodeCreated { record: folder_node(30, Some(node_id(1)), "x") }],
    );
    let error = database.rebuild(&valid_snapshot(), &[record], device_id(2), T1).unwrap_err();
    assert_eq!(error.code(), "db.rebuild.record_sequence");
}

#[test]
fn rebuild_applies_thumbnail_replacement_and_clearing() {
    let snapshot = valid_snapshot();
    let record = change_record(
        vault_id(1),
        6,
        5,
        device_id(2),
        vec![
            VaultOp::ThumbnailSet { node_id: node_id(3), inline_thumbnail: Some(vec![9]) },
            VaultOp::NodeUpdated {
                node_id: node_id(2),
                patch: NodeRecordPatch {
                    inline_thumbnail: Some(Some(vec![1, 1, 1])),
                    ..NodeRecordPatch::default()
                },
            },
        ],
    );
    let mut database = Database::open_in_memory().unwrap();
    let outcome =
        database.rebuild(&snapshot, std::slice::from_ref(&record), device_id(2), T1).unwrap();
    assert_eq!(outcome.thumbnails.len(), 2);
    assert_eq!(outcome.thumbnails[0].node_id, node_id(2));
    assert_eq!(outcome.thumbnails[0].bytes, vec![1, 1, 1]);
    assert_eq!(outcome.thumbnails[1].node_id, node_id(3));
    assert_eq!(outcome.thumbnails[1].bytes, vec![9]);

    let clear = change_record(
        vault_id(1),
        7,
        6,
        device_id(2),
        vec![VaultOp::ThumbnailSet { node_id: node_id(3), inline_thumbnail: None }],
    );
    let mut database = Database::open_in_memory().unwrap();
    let outcome = database.rebuild(&snapshot, &[record.clone(), clear], device_id(2), T1).unwrap();
    assert_eq!(outcome.thumbnails.len(), 1);
    assert_eq!(outcome.thumbnails[0].node_id, node_id(2));
}

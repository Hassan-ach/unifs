#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

mod fixtures;

use db::{ApplyOutcome, Database, JournalState};
use types::{
    AccountRecordPatch, AccountRole, AccountStatus, NodeRecordPatch, NodeStatus, VaultOp,
    VaultRevision,
};

use fixtures::{
    account_record, device_id, file_node, folder_node, node_id, part_record, plain_storage_config,
    request, vault_id, T0, T1,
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

fn root(database: &mut Database) {
    commit_ok(database, 100, &VaultOp::NodeCreated { record: folder_node(1, None, "root") });
}

#[test]
fn apply_without_journal_entry_is_rejected() {
    let mut database = initialized();
    let error = database
        .apply(
            VaultRevision(1),
            &VaultOp::NodeCreated { record: folder_node(1, None, "root") },
            request(10),
            T0,
        )
        .unwrap_err();
    assert_eq!(error.code(), "db.journal.entry_missing");
    assert!(database.nodes().unwrap().is_empty());
    assert_eq!(database.local_revision().unwrap().0, 0);
}

#[test]
fn apply_rejects_a_foreign_journal_kind() {
    let mut database = initialized();
    database.append_journal(request(10), db::JournalKind::Upload, b"payload", T0).unwrap();
    let error = database
        .apply(
            VaultRevision(1),
            &VaultOp::NodeCreated { record: folder_node(1, None, "root") },
            request(10),
            T0,
        )
        .unwrap_err();
    assert_eq!(error.code(), "db.journal.kind_mismatch");
    assert!(database.nodes().unwrap().is_empty());
}

#[test]
fn apply_rejects_an_already_applied_entry() {
    let mut database = initialized();
    let op = VaultOp::NodeCreated { record: folder_node(1, None, "root") };
    commit_ok(&mut database, 10, &op);
    let error = database.apply(VaultRevision(1), &op, request(10), T0).unwrap_err();
    assert_eq!(error.code(), "db.journal.entry_not_pending");
}

#[test]
fn apply_rejects_a_revision_mismatch_and_keeps_the_entry_pending() {
    let mut database = initialized();
    let first = VaultOp::NodeCreated { record: folder_node(1, None, "root") };
    database.append_vault_op(request(10), VaultRevision(1), &first, T0).unwrap();
    let error = database.apply(VaultRevision(2), &first, request(10), T0).unwrap_err();
    assert_eq!(error.code(), "db.journal.payload_mismatch");
    assert_eq!(database.journal_entry(request(10)).unwrap().unwrap().state, JournalState::Pending);
    database.apply(VaultRevision(1), &first, request(10), T0).unwrap();
    assert!(database.node(node_id(1)).unwrap().is_some());
    assert_eq!(database.journal_entry(request(10)).unwrap().unwrap().state, JournalState::Applied);
}

#[test]
fn apply_rejects_an_op_mismatch_and_keeps_the_entry_pending() {
    let mut database = initialized();
    let journaled = VaultOp::NodeCreated { record: folder_node(1, None, "root") };
    let different = VaultOp::NodeCreated { record: folder_node(2, None, "other-root") };
    database.append_vault_op(request(10), VaultRevision(1), &journaled, T0).unwrap();
    let error = database.apply(VaultRevision(1), &different, request(10), T0).unwrap_err();
    assert_eq!(error.code(), "db.journal.payload_mismatch");
    assert_eq!(database.journal_entry(request(10)).unwrap().unwrap().state, JournalState::Pending);
    assert!(database.nodes().unwrap().is_empty());
}

#[test]
fn failed_commit_rolls_back_journal_and_projection() {
    let mut database = initialized();
    root(&mut database);
    let error = commit(
        &mut database,
        20,
        &VaultOp::NodeCreated { record: folder_node(2, None, "second-root") },
    )
    .unwrap_err();
    assert_eq!(error.code(), "db.projection.root_exists");
    assert!(database.journal_entry(request(20)).unwrap().is_none());
    assert_eq!(database.nodes().unwrap().len(), 1);
    assert_eq!(database.local_revision().unwrap().0, 1);
}

#[test]
fn revision_regression_is_rejected() {
    let mut database = initialized();
    root(&mut database);
    let error = database
        .commit_op(
            request(20),
            VaultRevision(0),
            &VaultOp::NodeCreated { record: folder_node(2, Some(node_id(1)), "folder") },
            T0,
        )
        .unwrap_err();
    assert_eq!(error.code(), "db.journal.revision_regression");
    assert!(database.journal_entry(request(20)).unwrap().is_none());
}

#[test]
fn several_operations_may_share_a_revision() {
    let mut database = initialized();
    let revision = VaultRevision(1);
    database
        .commit_op(
            request(10),
            revision,
            &VaultOp::NodeCreated { record: folder_node(1, None, "root") },
            T0,
        )
        .unwrap();
    database
        .commit_op(
            request(11),
            revision,
            &VaultOp::NodeCreated { record: folder_node(2, Some(node_id(1)), "folder") },
            T0,
        )
        .unwrap();
    assert_eq!(database.local_revision().unwrap(), revision);
    assert_eq!(database.nodes().unwrap().len(), 2);
}

#[test]
fn accounts_add_update_and_remove() {
    let mut database = initialized();
    let master = account_record(10, AccountRole::Master, AccountStatus::Active, "master");
    let secondary = account_record(11, AccountRole::Secondary, AccountStatus::Active, "second");
    commit_ok(&mut database, 200, &VaultOp::AccountAdded { record: master.clone() });
    commit_ok(&mut database, 201, &VaultOp::AccountAdded { record: secondary.clone() });
    assert_eq!(database.accounts().unwrap().len(), 2);

    let error =
        commit(&mut database, 202, &VaultOp::AccountAdded { record: master.clone() }).unwrap_err();
    assert_eq!(error.code(), "db.projection.account_exists");

    let patch = AccountRecordPatch {
        display_identifier: Some("renamed".to_owned()),
        status: Some(AccountStatus::Disconnected),
        total_capacity_bytes: Some(None),
        used_capacity_bytes: Some(Some(42)),
        ..AccountRecordPatch::default()
    };
    commit_ok(
        &mut database,
        203,
        &VaultOp::AccountUpdated { account_id: secondary.account_id, patch },
    );
    let updated = database.account(secondary.account_id).unwrap().unwrap();
    assert_eq!(updated.display_identifier, "renamed");
    assert_eq!(updated.status, AccountStatus::Disconnected);
    assert!(updated.total_capacity_bytes.is_none());
    assert_eq!(updated.used_capacity_bytes, Some(42));

    let error = commit(
        &mut database,
        204,
        &VaultOp::AccountUpdated {
            account_id: secondary.account_id,
            patch: AccountRecordPatch { role: Some(AccountRole::Master), ..Default::default() },
        },
    )
    .unwrap_err();
    assert_eq!(error.code(), "db.projection.master_exists");

    commit_ok(&mut database, 205, &VaultOp::AccountRemoved { account_id: secondary.account_id });
    assert_eq!(database.accounts().unwrap().len(), 1);
    commit_ok(&mut database, 206, &VaultOp::AccountRemoved { account_id: secondary.account_id });
    assert_eq!(database.accounts().unwrap().len(), 1);
}

#[test]
fn account_removal_is_rejected_while_parts_reference_it() {
    let mut database = initialized();
    let master = account_record(10, AccountRole::Master, AccountStatus::Active, "master");
    let secondary = account_record(11, AccountRole::Secondary, AccountStatus::Active, "second");
    commit_ok(&mut database, 200, &VaultOp::AccountAdded { record: master });
    commit_ok(&mut database, 201, &VaultOp::AccountAdded { record: secondary.clone() });
    root(&mut database);
    commit_ok(
        &mut database,
        202,
        &VaultOp::NodeCreated { record: file_node(5, Some(node_id(1)), "file.txt", 4) },
    );
    commit_ok(
        &mut database,
        203,
        &VaultOp::PartsSet {
            file_id: node_id(5),
            parts: vec![part_record(node_id(5), 0, 0, 4, secondary.account_id)],
        },
    );
    let error =
        commit(&mut database, 204, &VaultOp::AccountRemoved { account_id: secondary.account_id })
            .unwrap_err();
    assert_eq!(error.code(), "db.projection.account_in_use");
    assert!(database.account(secondary.account_id).unwrap().is_some());
}

#[test]
fn node_creation_enforces_tree_rules() {
    let mut database = initialized();
    root(&mut database);
    let error = commit(
        &mut database,
        101,
        &VaultOp::NodeCreated { record: folder_node(2, None, "second-root") },
    )
    .unwrap_err();
    assert_eq!(error.code(), "db.projection.root_exists");

    let error =
        commit(&mut database, 102, &VaultOp::NodeCreated { record: file_node(3, None, "file", 1) })
            .unwrap_err();
    assert_eq!(error.code(), "db.projection.root_not_folder");

    let error = commit(
        &mut database,
        103,
        &VaultOp::NodeCreated { record: folder_node(4, Some(node_id(99)), "orphan") },
    )
    .unwrap_err();
    assert_eq!(error.code(), "db.projection.parent_missing");

    commit_ok(
        &mut database,
        104,
        &VaultOp::NodeCreated { record: file_node(5, Some(node_id(1)), "file.txt", 1) },
    );
    let error = commit(
        &mut database,
        105,
        &VaultOp::NodeCreated { record: folder_node(6, Some(node_id(5)), "under-file") },
    )
    .unwrap_err();
    assert_eq!(error.code(), "db.projection.parent_not_folder");

    commit_ok(
        &mut database,
        106,
        &VaultOp::NodeCreated { record: folder_node(7, Some(node_id(1)), "folder") },
    );
    let error = commit(
        &mut database,
        107,
        &VaultOp::NodeCreated { record: folder_node(7, Some(node_id(1)), "again") },
    )
    .unwrap_err();
    assert_eq!(error.code(), "db.projection.node_exists");
}

#[test]
fn node_reads_are_ordered_and_scoped() {
    let mut database = initialized();
    root(&mut database);
    commit_ok(
        &mut database,
        101,
        &VaultOp::NodeCreated { record: folder_node(2, Some(node_id(1)), "b-folder") },
    );
    commit_ok(
        &mut database,
        102,
        &VaultOp::NodeCreated { record: folder_node(3, Some(node_id(1)), "a-folder") },
    );
    let children = database.children_of(node_id(1)).unwrap();
    assert_eq!(children.len(), 2);
    assert_eq!(children[0].record.name, "a-folder");
    assert_eq!(children[1].record.name, "b-folder");
    assert_eq!(database.root_node().unwrap().unwrap().record.node_id, node_id(1));
    assert!(database.children_of(node_id(3)).unwrap().is_empty());
}

#[test]
fn node_update_applies_patches_and_validates_the_result() {
    let mut database = initialized();
    root(&mut database);
    commit_ok(
        &mut database,
        101,
        &VaultOp::NodeCreated { record: folder_node(2, Some(node_id(1)), "folder") },
    );
    commit_ok(
        &mut database,
        102,
        &VaultOp::NodeUpdated {
            node_id: node_id(2),
            patch: NodeRecordPatch {
                name: Some("renamed".to_owned()),
                modified_at: Some(T1),
                ..NodeRecordPatch::default()
            },
        },
    );
    let node = database.node(node_id(2)).unwrap().unwrap();
    assert_eq!(node.record.name, "renamed");
    assert_eq!(node.record.modified_at, T1);

    let error = commit(
        &mut database,
        103,
        &VaultOp::NodeUpdated {
            node_id: node_id(2),
            patch: NodeRecordPatch {
                status: Some(NodeStatus::Flagged),
                ..NodeRecordPatch::default()
            },
        },
    )
    .unwrap_err();
    assert_eq!(error.code(), "db.projection.invalid_node");
    assert_eq!(database.node(node_id(2)).unwrap().unwrap().record.name, "renamed");
}

#[test]
fn node_move_rejects_root_self_descendant_and_file_targets() {
    let mut database = initialized();
    root(&mut database);
    commit_ok(
        &mut database,
        101,
        &VaultOp::NodeCreated { record: folder_node(2, Some(node_id(1)), "a") },
    );
    commit_ok(
        &mut database,
        102,
        &VaultOp::NodeCreated { record: folder_node(3, Some(node_id(2)), "b") },
    );
    commit_ok(
        &mut database,
        103,
        &VaultOp::NodeCreated { record: file_node(4, Some(node_id(1)), "file.txt", 1) },
    );

    let error = commit(
        &mut database,
        104,
        &VaultOp::NodeMoved { node_id: node_id(1), new_parent_id: node_id(2) },
    )
    .unwrap_err();
    assert_eq!(error.code(), "db.projection.root_move");

    let error = commit(
        &mut database,
        105,
        &VaultOp::NodeMoved { node_id: node_id(2), new_parent_id: node_id(3) },
    )
    .unwrap_err();
    assert_eq!(error.code(), "db.projection.cycle");

    let error = commit(
        &mut database,
        106,
        &VaultOp::NodeMoved { node_id: node_id(3), new_parent_id: node_id(4) },
    )
    .unwrap_err();
    assert_eq!(error.code(), "db.projection.parent_not_folder");

    commit_ok(
        &mut database,
        107,
        &VaultOp::NodeMoved { node_id: node_id(3), new_parent_id: node_id(1) },
    );
    assert_eq!(database.node(node_id(3)).unwrap().unwrap().record.parent_id, Some(node_id(1)));
}

#[test]
fn node_delete_cascades_and_protects_the_root() {
    let mut database = initialized();
    let master = account_record(10, AccountRole::Master, AccountStatus::Active, "master");
    commit_ok(&mut database, 200, &VaultOp::AccountAdded { record: master.clone() });
    root(&mut database);
    commit_ok(
        &mut database,
        101,
        &VaultOp::NodeCreated { record: folder_node(2, Some(node_id(1)), "a") },
    );
    commit_ok(
        &mut database,
        102,
        &VaultOp::NodeCreated { record: folder_node(3, Some(node_id(2)), "b") },
    );
    commit_ok(
        &mut database,
        103,
        &VaultOp::NodeCreated { record: file_node(4, Some(node_id(3)), "file.txt", 4) },
    );
    commit_ok(
        &mut database,
        104,
        &VaultOp::PartsSet {
            file_id: node_id(4),
            parts: vec![part_record(node_id(4), 0, 0, 4, master.account_id)],
        },
    );
    assert_eq!(database.parts(node_id(4)).unwrap().len(), 1);

    commit_ok(&mut database, 105, &VaultOp::NodeDeleted { node_id: node_id(2) });
    assert!(database.node(node_id(2)).unwrap().is_none());
    assert!(database.node(node_id(3)).unwrap().is_none());
    assert!(database.node(node_id(4)).unwrap().is_none());
    assert!(database.parts(node_id(4)).unwrap().is_empty());

    let error =
        commit(&mut database, 106, &VaultOp::NodeDeleted { node_id: node_id(1) }).unwrap_err();
    assert_eq!(error.code(), "db.projection.root_delete");

    commit_ok(&mut database, 107, &VaultOp::NodeDeleted { node_id: node_id(9) });
}

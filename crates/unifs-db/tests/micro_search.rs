#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod fixtures;

use std::fs;

use unifs_db::Database;
use unifs_types::{VaultOp, VaultRevision};

use fixtures::{device_id, folder_node, node_id, plain_storage_config, request, vault_id, T0};

fn initialized() -> Database {
    let mut database = Database::open_in_memory().unwrap();
    database.initialize_vault(vault_id(1), device_id(2), &plain_storage_config()).unwrap();
    database
}

fn commit_ok(database: &mut Database, id: u128, op: &VaultOp) {
    let revision = VaultRevision(database.local_revision().unwrap().0 + 1);
    database.commit_op(request(id), revision, op, T0).unwrap();
}

fn tree(database: &mut Database) {
    commit_ok(database, 100, &VaultOp::NodeCreated { record: folder_node(1, None, "root") });
    let names = ["report.txt", "quarterly-report.pdf", "report-2024.txt", "notes.md"];
    for (index, name) in names.iter().enumerate() {
        commit_ok(
            database,
            200 + index as u128,
            &VaultOp::NodeCreated {
                record: folder_node(10 + index as u128, Some(node_id(1)), name),
            },
        );
    }
}

fn expected_sets() -> Vec<(String, Vec<String>)> {
    fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/search_queries.txt"))
        .unwrap()
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let mut parts = line.splitn(2, '|');
            let query = parts.next().unwrap().to_owned();
            let names = parts
                .next()
                .unwrap()
                .split(',')
                .filter(|name| !name.is_empty())
                .map(ToOwned::to_owned)
                .collect();
            (query, names)
        })
        .collect()
}

#[test]
fn fixture_queries_match_expected_name_sets() {
    let mut database = initialized();
    tree(&mut database);
    for (query, expected) in expected_sets() {
        let mut names: Vec<String> =
            database.search(&query, 100).unwrap().into_iter().map(|hit| hit.name).collect();
        names.sort();
        let mut expected = expected;
        expected.sort();
        assert_eq!(names, expected, "query {query}");
    }
}

#[test]
fn empty_query_and_zero_limit_return_nothing() {
    let mut database = initialized();
    tree(&mut database);
    assert!(database.search("", 10).unwrap().is_empty());
    assert!(database.search("   ", 10).unwrap().is_empty());
    assert!(database.search("report", 0).unwrap().is_empty());
}

#[test]
fn limit_caps_the_result_count() {
    let mut database = initialized();
    tree(&mut database);
    assert_eq!(database.search("report", 2).unwrap().len(), 2);
    assert_eq!(database.search("report", 100).unwrap().len(), 3);
}

#[test]
fn rename_and_delete_update_the_index() {
    let mut database = initialized();
    tree(&mut database);
    commit_ok(
        &mut database,
        300,
        &VaultOp::NodeUpdated {
            node_id: node_id(10),
            patch: unifs_types::NodeRecordPatch {
                name: Some("summary.txt".to_owned()),
                ..Default::default()
            },
        },
    );
    let names: Vec<String> =
        database.search("report", 100).unwrap().into_iter().map(|hit| hit.name).collect();
    assert!(!names.iter().any(|name| name == "report.txt"));
    assert_eq!(database.search("summary", 10).unwrap().len(), 1);

    commit_ok(&mut database, 301, &VaultOp::NodeDeleted { node_id: node_id(10) });
    assert!(database.search("summary", 10).unwrap().is_empty());
}

#[test]
fn equal_rank_ties_follow_node_identifier_order() {
    let mut database = initialized();
    commit_ok(&mut database, 100, &VaultOp::NodeCreated { record: folder_node(1, None, "root") });
    commit_ok(
        &mut database,
        101,
        &VaultOp::NodeCreated { record: folder_node(21, Some(node_id(1)), "same") },
    );
    commit_ok(
        &mut database,
        102,
        &VaultOp::NodeCreated { record: folder_node(20, Some(node_id(1)), "same") },
    );
    let hits = database.search("same", 10).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].node_id, node_id(20));
    assert_eq!(hits[1].node_id, node_id(21));
}

#[test]
fn a_deleted_subtree_leaves_no_search_hits() {
    let mut database = initialized();
    tree(&mut database);
    commit_ok(
        &mut database,
        300,
        &VaultOp::NodeCreated { record: folder_node(50, Some(node_id(1)), "docs") },
    );
    commit_ok(
        &mut database,
        301,
        &VaultOp::NodeCreated { record: folder_node(51, Some(node_id(50)), "payments") },
    );
    assert_eq!(database.search("payments", 10).unwrap().len(), 1);
    commit_ok(&mut database, 302, &VaultOp::NodeDeleted { node_id: node_id(50) });
    assert!(database.search("payments", 10).unwrap().is_empty());
}

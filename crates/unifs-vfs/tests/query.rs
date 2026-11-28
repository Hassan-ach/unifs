#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use support::{file, folder, id, root};
use unifs_types::{NodeKind, NodeStatus};
use unifs_vfs::{Error, SearchQuery, Tree};

fn tree() -> Tree {
    let mut flagged_photo = file(id(6), Some(id(3)), "photo.jpg");
    flagged_photo.status = NodeStatus::Flagged;
    flagged_photo.mime_type = Some("image/jpeg".to_owned());
    let mut markdown = file(id(5), Some(id(3)), "notes.md");
    markdown.mime_type = Some("text/markdown".to_owned());

    Tree::build(vec![
        root(),
        folder(id(2), Some(id(1)), "alpha"),
        folder(id(3), Some(id(1)), "beta"),
        file(id(4), Some(id(2)), "notes.txt"),
        markdown,
        flagged_photo,
    ])
    .unwrap()
}

fn names(summaries: &[unifs_vfs::NodeSummary]) -> Vec<&str> {
    summaries.iter().map(|summary| summary.name.as_str()).collect()
}

#[test]
fn list_root_children_is_sorted_by_name() {
    let tree = tree();
    let children = tree.list_children(id(1)).unwrap();
    assert_eq!(names(&children), vec!["alpha", "beta"]);
    assert_eq!(children[0].kind, NodeKind::Folder);
}

#[test]
fn list_nested_children_returns_direct_children_only() {
    let tree = tree();
    let children = tree.list_children(id(2)).unwrap();
    assert_eq!(names(&children), vec!["notes.txt"]);
    assert_eq!(children[0].parent_id, Some(id(2)));
}

#[test]
fn list_children_of_a_file_is_rejected() {
    let tree = tree();
    assert_eq!(tree.list_children(id(4)).unwrap_err(), Error::ParentNotFolder);
}

#[test]
fn list_children_of_a_missing_node_is_rejected() {
    let tree = tree();
    assert_eq!(tree.list_children(id(99)).unwrap_err(), Error::NodeNotFound);
}

#[test]
fn empty_search_returns_every_non_root_node_in_order() {
    let tree = tree();
    let results = tree.search(&SearchQuery::default());
    assert_eq!(names(&results), vec!["alpha", "beta", "notes.md", "notes.txt", "photo.jpg"]);
}

#[test]
fn name_search_is_a_case_insensitive_substring_match() {
    let tree = tree();
    let query = SearchQuery { name_contains: Some("NOTE".to_owned()), ..SearchQuery::default() };
    assert_eq!(names(&tree.search(&query)), vec!["notes.md", "notes.txt"]);
}

#[test]
fn kind_filter_selects_folders_or_files() {
    let tree = tree();
    let folders = SearchQuery { kind: Some(NodeKind::Folder), ..SearchQuery::default() };
    let files = SearchQuery { kind: Some(NodeKind::File), ..SearchQuery::default() };
    assert_eq!(names(&tree.search(&folders)), vec!["alpha", "beta"]);
    assert_eq!(names(&tree.search(&files)), vec!["notes.md", "notes.txt", "photo.jpg"]);
}

#[test]
fn status_filter_selects_flagged_nodes() {
    let tree = tree();
    let query = SearchQuery { status: Some(NodeStatus::Flagged), ..SearchQuery::default() };
    assert_eq!(names(&tree.search(&query)), vec!["photo.jpg"]);
}

#[test]
fn mime_filter_is_case_insensitive_and_excludes_absent_mime() {
    let tree = tree();
    let query = SearchQuery { mime_type: Some("TEXT/PLAIN".to_owned()), ..SearchQuery::default() };
    assert_eq!(names(&tree.search(&query)), vec!["notes.txt"]);
    let missing =
        SearchQuery { mime_type: Some("application/pdf".to_owned()), ..SearchQuery::default() };
    assert!(tree.search(&missing).is_empty());
}

#[test]
fn search_never_returns_the_root() {
    let tree = tree();
    let query = SearchQuery { name_contains: Some("root".to_owned()), ..SearchQuery::default() };
    assert!(tree.search(&query).is_empty());
}

#[test]
fn criteria_are_combined_with_and() {
    let tree = tree();
    let query = SearchQuery {
        name_contains: Some("notes".to_owned()),
        kind: Some(NodeKind::File),
        mime_type: Some("text/plain".to_owned()),
        status: Some(NodeStatus::Complete),
    };
    assert_eq!(names(&tree.search(&query)), vec!["notes.txt"]);
}

#[test]
fn summary_carries_node_metadata_without_thumbnail_bytes() {
    let tree = tree();
    let results = tree.search(&SearchQuery::default());
    let notes = results.iter().find(|summary| summary.name == "notes.txt").unwrap();
    assert_eq!(notes.node_id, id(4));
    assert_eq!(notes.parent_id, Some(id(2)));
    assert_eq!(notes.kind, NodeKind::File);
    assert_eq!(notes.status, NodeStatus::Complete);
    assert_eq!(notes.mime_type.as_deref(), Some("text/plain"));
    assert_eq!(notes.size_bytes, Some(4));
    assert_eq!(notes.stored_size_bytes, Some(4));
}

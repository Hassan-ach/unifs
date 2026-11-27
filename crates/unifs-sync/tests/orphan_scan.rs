#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use std::collections::HashSet;

use unifs_provider_api::ObjectInfo;
use unifs_sync::plan_orphan_scan;
use unifs_types::ProviderObjectId;

use support::{object, timestamp};

fn referenced(ids: &[&str]) -> HashSet<ProviderObjectId> {
    ids.iter().map(|id| ProviderObjectId::parse_bytes(id.as_bytes()).unwrap()).collect()
}

fn object_without_parsed_time(name: &str, id: &str) -> ObjectInfo {
    let mut info = object(name, 0, id);
    info.created_at.parsed_unix_ms = None;
    info
}

#[test]
fn a_referenced_object_is_never_a_candidate() {
    let listed = vec![object("aaaa", 1_000, "id-a")];
    let plan = plan_orphan_scan(&listed, &referenced(&["id-a"]), timestamp(10_000), 0);
    assert!(plan.candidates.is_empty());
    assert!(plan.deferred.is_empty());
}

#[test]
fn an_old_unreferenced_object_is_a_candidate() {
    let listed = vec![object("aaaa", 1_000, "id-a")];
    let plan = plan_orphan_scan(&listed, &referenced(&[]), timestamp(10_000), 5_000);
    assert_eq!(plan.candidates.len(), 1);
    assert_eq!(plan.candidates[0].object.name, b"aaaa");
    assert_eq!(plan.candidates[0].age_ms, 9_000);
}

#[test]
fn an_unreferenced_object_inside_the_window_is_deferred() {
    let listed = vec![object("aaaa", 9_000, "id-a")];
    let plan = plan_orphan_scan(&listed, &referenced(&[]), timestamp(10_000), 5_000);
    assert!(plan.candidates.is_empty());
    assert_eq!(plan.deferred.len(), 1);
}

#[test]
fn the_safety_window_boundary_is_inclusive() {
    let listed = vec![object("aaaa", 5_000, "id-a")];
    let plan = plan_orphan_scan(&listed, &referenced(&[]), timestamp(10_000), 5_000);
    assert_eq!(plan.candidates.len(), 1);
    assert_eq!(plan.candidates[0].age_ms, 5_000);
}

#[test]
fn a_zero_window_reports_an_object_created_now() {
    let listed = vec![object("aaaa", 10_000, "id-a")];
    let plan = plan_orphan_scan(&listed, &referenced(&[]), timestamp(10_000), 0);
    assert_eq!(plan.candidates.len(), 1);
    assert_eq!(plan.candidates[0].age_ms, 0);
}

#[test]
fn a_future_creation_time_is_deferred() {
    let listed = vec![object("aaaa", 20_000, "id-a")];
    let plan = plan_orphan_scan(&listed, &referenced(&[]), timestamp(10_000), 0);
    assert!(plan.candidates.is_empty());
    assert_eq!(plan.deferred.len(), 1);
}

#[test]
fn an_unparsed_creation_time_is_deferred() {
    let listed = vec![object_without_parsed_time("aaaa", "id-a")];
    let plan = plan_orphan_scan(&listed, &referenced(&[]), timestamp(10_000), 0);
    assert!(plan.candidates.is_empty());
    assert_eq!(plan.deferred.len(), 1);
}

#[test]
fn an_invalid_provider_id_is_treated_as_unreferenced() {
    let mut listed = vec![object("aaaa", 1_000, "id-a")];
    listed[0].provider_object_id = vec![0xff, 0xfe];
    let plan = plan_orphan_scan(&listed, &referenced(&["id-a"]), timestamp(10_000), 0);
    assert_eq!(plan.candidates.len(), 1);
}

#[test]
fn candidates_and_deferred_objects_sort_deterministically() {
    let listed = vec![
        object("zzzz", 2_000, "id-z"),
        object("aaaa", 2_000, "id-b"),
        object("aaaa", 2_000, "id-a"),
        object("recent", 9_500, "id-r"),
    ];
    let plan = plan_orphan_scan(&listed, &referenced(&[]), timestamp(10_000), 5_000);
    let candidate_names: Vec<&[u8]> =
        plan.candidates.iter().map(|candidate| candidate.object.name.as_slice()).collect();
    assert_eq!(candidate_names, vec![b"aaaa".as_slice(), b"aaaa".as_slice(), b"zzzz".as_slice()]);
    assert_eq!(plan.candidates[0].object.provider_object_id, b"id-a");
    assert_eq!(plan.candidates[1].object.provider_object_id, b"id-b");
    assert_eq!(plan.deferred.len(), 1);
}

#[test]
fn the_orphan_plan_is_a_report_only() {
    let listed = vec![object("aaaa", 1_000, "id-a")];
    let plan = plan_orphan_scan(&listed, &referenced(&[]), timestamp(10_000), 0);
    assert_eq!(plan.candidates.len(), 1);
    assert_eq!(plan.deferred.len(), 0);
}

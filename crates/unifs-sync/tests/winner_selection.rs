#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use std::fs;

use unifs_sync::{change_record_candidate, select_revision_winner, RevisionCandidate};
use unifs_types::ErrorKind;

use support::{change_object, revision};

fn fixture_rows() -> Vec<(i64, String, String, bool)> {
    let path = format!("{}/tests/fixtures/winner_order.txt", env!("CARGO_MANIFEST_DIR"));
    let text = fs::read_to_string(path).expect("winner fixture");
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let mut parts = line.split('\t');
            let created = parts.next().expect("created").parse().expect("created number");
            let suffix = parts.next().expect("suffix").to_owned();
            let id = parts.next().expect("id").to_owned();
            let wins = parts.next().expect("winner flag") == "yes";
            (created, suffix, id, wins)
        })
        .collect()
}

fn candidates(rows: &[(i64, String, String, bool)]) -> Vec<RevisionCandidate> {
    rows.iter()
        .map(|(created, suffix, id, _)| {
            change_record_candidate(&change_object(3, suffix, *created, id)).expect("candidate")
        })
        .collect()
}

#[test]
fn fixture_names_the_earliest_created_candidate() {
    let rows = fixture_rows();
    let winner = select_revision_winner(&candidates(&rows), revision(3)).expect("winner");
    let expected = rows.iter().find(|row| row.3).expect("expected row");
    assert_eq!(winner.name.suffix_hex(), expected.1);
}

#[test]
fn empty_candidate_list_has_no_winner() {
    assert!(select_revision_winner(&[], revision(3)).is_none());
}

#[test]
fn earlier_creation_time_wins_even_with_a_larger_suffix() {
    let candidates = vec![
        change_record_candidate(&change_object(2, "ffffffff", 20, "a")).unwrap(),
        change_record_candidate(&change_object(2, "00000001", 10, "b")).unwrap(),
    ];
    let winner = select_revision_winner(&candidates, revision(2)).unwrap();
    assert_eq!(winner.name.suffix_hex(), "00000001");
}

#[test]
fn equal_creation_time_uses_the_smaller_suffix() {
    let candidates = vec![
        change_record_candidate(&change_object(2, "fffffffe", 10, "a")).unwrap(),
        change_record_candidate(&change_object(2, "00000001", 10, "b")).unwrap(),
    ];
    let winner = select_revision_winner(&candidates, revision(2)).unwrap();
    assert_eq!(winner.name.suffix_hex(), "00000001");
}

#[test]
fn equal_creation_and_suffix_uses_the_smaller_object_id() {
    let candidates = vec![
        change_record_candidate(&change_object(2, "00000001", 10, "object-z")).unwrap(),
        change_record_candidate(&change_object(2, "00000001", 10, "object-a")).unwrap(),
    ];
    let winner = select_revision_winner(&candidates, revision(2)).unwrap();
    assert_eq!(winner.object.provider_object_id, b"object-a");
}

#[test]
fn candidates_for_other_revisions_are_ignored() {
    let candidates = vec![
        change_record_candidate(&change_object(2, "00000001", 10, "a")).unwrap(),
        change_record_candidate(&change_object(3, "00000002", 5, "b")).unwrap(),
    ];
    let winner = select_revision_winner(&candidates, revision(2)).unwrap();
    assert_eq!(winner.name.suffix_hex(), "00000001");
}

#[test]
fn a_non_change_object_name_is_rejected() {
    let object = support::object("envelope-00000000000000000001", 1, "a");
    let error = change_record_candidate(&object).unwrap_err();
    assert_eq!(error.code(), "sync.name.change");
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
}

#[test]
fn a_change_name_with_uppercase_suffix_is_rejected() {
    let object = support::object("change-00000000000000000002-ABCDEF12", 1, "a");
    let error = change_record_candidate(&object).unwrap_err();
    assert_eq!(error.code(), "sync.name.change");
}

#[test]
fn a_non_utf8_object_name_is_rejected() {
    let mut object = support::object("change-00000000000000000002-00000001", 1, "a");
    object.name = vec![0xff, 0xfe];
    let error = change_record_candidate(&object).unwrap_err();
    assert_eq!(error.code(), "sync.name.change");
}

#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use sync::{envelope_candidate, select_envelope};
use types::{EnvelopeRevision, ErrorKind};

use support::{envelope_object, object};

fn candidate(revision: u64, created: i64, id: &str) -> sync::EnvelopeCandidate {
    envelope_candidate(&envelope_object(revision, created, id)).unwrap()
}

#[test]
fn empty_candidate_list_has_no_envelope() {
    assert!(select_envelope(&[]).is_none());
}

#[test]
fn the_highest_revision_wins_even_when_created_first() {
    let candidates = vec![candidate(9, 1, "old-high"), candidate(8, 50, "new-low")];
    let winner = select_envelope(&candidates).unwrap();
    assert_eq!(winner.name.revision(), EnvelopeRevision(9));
}

#[test]
fn equal_revisions_choose_the_earliest_creation() {
    let candidates = vec![candidate(9, 50, "a"), candidate(9, 10, "b")];
    let winner = select_envelope(&candidates).unwrap();
    assert_eq!(winner.object.provider_object_id, b"b");
}

#[test]
fn equal_revision_and_creation_choose_the_smaller_object_id() {
    let candidates = vec![candidate(9, 10, "object-z"), candidate(9, 10, "object-a")];
    let winner = select_envelope(&candidates).unwrap();
    assert_eq!(winner.object.provider_object_id, b"object-a");
}

#[test]
fn a_non_envelope_name_is_rejected() {
    let error = envelope_candidate(&object("snapshot-00000000000000000001", 1, "a")).unwrap_err();
    assert_eq!(error.code(), "sync.name.envelope");
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
}

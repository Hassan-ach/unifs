#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use unifs_sync::{envelope_candidate, resolve_envelope_race, select_envelope, EnvelopeResolution};
use unifs_types::{EnvelopeRevision, ErrorKind};

use support::{envelope_object, object};

fn candidate(revision: u64, created: i64, id: &str) -> unifs_sync::EnvelopeCandidate {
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

#[test]
fn the_local_envelope_wins_when_it_is_the_highest_and_earliest() {
    let local = candidate(9, 10, "local");
    let listed = vec![local.clone(), candidate(9, 20, "remote")];
    match resolve_envelope_race(&local, &listed).unwrap() {
        EnvelopeResolution::Won { revision } => assert_eq!(revision, EnvelopeRevision(9)),
        EnvelopeResolution::Lost(_) => panic!("local envelope should win"),
    }
}

#[test]
fn a_losing_local_envelope_deletes_only_itself_and_retries_on_top() {
    let local = candidate(9, 20, "local");
    let winner = candidate(9, 10, "remote");
    let listed = vec![local.clone(), winner.clone()];
    match resolve_envelope_race(&local, &listed).unwrap() {
        EnvelopeResolution::Won { .. } => panic!("local envelope should lose"),
        EnvelopeResolution::Lost(lost) => {
            assert_eq!(lost.winner.object.provider_object_id, b"remote");
            assert_eq!(lost.delete_object_id, b"local");
            assert_eq!(lost.retry_revision, EnvelopeRevision(10));
        }
    }
}

#[test]
fn a_higher_listed_envelope_beats_the_local_revision() {
    let local = candidate(9, 10, "local");
    let listed = vec![local.clone(), candidate(10, 20, "remote")];
    match resolve_envelope_race(&local, &listed).unwrap() {
        EnvelopeResolution::Won { .. } => panic!("a higher revision must win"),
        EnvelopeResolution::Lost(lost) => {
            assert_eq!(lost.winner.name.revision(), EnvelopeRevision(10));
            assert_eq!(lost.retry_revision, EnvelopeRevision(11));
        }
    }
}

#[test]
fn a_winner_at_the_envelope_revision_maximum_cannot_be_extended() {
    let local = candidate(u64::MAX, 20, "local");
    let winner = candidate(u64::MAX, 10, "remote");
    let error = resolve_envelope_race(&local, &[local.clone(), winner]).unwrap_err();
    assert_eq!(error.code(), "sync.envelope.overflow");
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
}

#[test]
fn a_local_envelope_absent_from_the_listing_is_an_error() {
    let local = candidate(9, 20, "local");
    let other = candidate(10, 10, "remote");
    let error = resolve_envelope_race(&local, &[other]).unwrap_err();
    assert_eq!(error.code(), "sync.envelope.missing");
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
}

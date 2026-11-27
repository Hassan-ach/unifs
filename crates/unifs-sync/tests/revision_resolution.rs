#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use unifs_sync::{change_record_candidate, resolve_revision_race, RevisionResolution};
use unifs_types::ErrorKind;

use support::{change_object, revision};

fn candidate(
    revision_value: u64,
    suffix: &str,
    created: i64,
    id: &str,
) -> unifs_sync::RevisionCandidate {
    change_record_candidate(&change_object(revision_value, suffix, created, id)).unwrap()
}

#[test]
fn the_earliest_local_record_wins_and_is_kept() {
    let local = candidate(4, "00000001", 10, "local");
    let listed = vec![local.clone(), candidate(4, "00000002", 20, "remote")];
    let resolution = resolve_revision_race(&local, &listed).unwrap();
    match resolution {
        RevisionResolution::Won { name } => assert_eq!(name, local.name),
        RevisionResolution::Lost(_) => panic!("local record should win"),
    }
}

#[test]
fn a_later_local_record_loses_and_deletes_only_itself() {
    let local = candidate(4, "00000002", 20, "local");
    let winner = candidate(4, "00000001", 10, "remote");
    let listed = vec![winner.clone(), local.clone()];
    let resolution = resolve_revision_race(&local, &listed).unwrap();
    match resolution {
        RevisionResolution::Won { .. } => panic!("local record should lose"),
        RevisionResolution::Lost(lost) => {
            assert_eq!(lost.winner.object.provider_object_id, b"remote");
            assert_eq!(lost.winner.name, winner.name);
            assert_eq!(lost.delete_object_id, b"local");
            assert_eq!(lost.retry_revision, revision(5));
        }
    }
}

#[test]
fn an_equal_suffix_with_a_different_object_loses() {
    let local = candidate(4, "00000001", 10, "local");
    let winner = candidate(4, "00000001", 5, "remote");
    let resolution = resolve_revision_race(&local, &[local.clone(), winner]).unwrap();
    match resolution {
        RevisionResolution::Won { .. } => panic!("earlier creation should win"),
        RevisionResolution::Lost(lost) => {
            assert_eq!(lost.winner.object.provider_object_id, b"remote");
            assert_eq!(lost.delete_object_id, b"local");
        }
    }
}

#[test]
fn a_winner_at_the_revision_maximum_cannot_be_extended() {
    let local = candidate(u64::MAX, "00000002", 20, "local");
    let winner = candidate(u64::MAX, "00000001", 10, "remote");
    let error = resolve_revision_race(&local, &[local.clone(), winner]).unwrap_err();
    assert_eq!(error.code(), "sync.revision.overflow");
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
}

#[test]
fn a_local_candidate_absent_from_the_listing_is_an_error() {
    let local = candidate(4, "00000002", 20, "local");
    let other = candidate(4, "00000001", 10, "remote");
    let error = resolve_revision_race(&local, &[other]).unwrap_err();
    assert_eq!(error.code(), "sync.revision.missing");
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
}

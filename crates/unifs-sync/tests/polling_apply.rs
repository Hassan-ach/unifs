#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use std::collections::BTreeMap;

use unifs_sync::{
    change_record_candidate, plan_poll, AppliedLog, PollAction, PollInput, PollState,
    RebuildReason, RotationObservation,
};
use unifs_types::VaultRevision;

use support::{change_object, record_name, revision, timestamp};

fn candidate(rev: u64, suffix: &str, created: i64, id: &str) -> unifs_sync::RevisionCandidate {
    change_record_candidate(&change_object(rev, suffix, created, id)).unwrap()
}

fn poll(
    applied: AppliedLog,
    records: &[unifs_sync::RevisionCandidate],
    now_ms: i64,
) -> unifs_sync::PollPlan {
    let state = PollState { applied, paused_for_rotation: false };
    let input = PollInput {
        records,
        rotation: RotationObservation::None,
        now: timestamp(now_ms),
        poll_interval_ms: 60_000,
        snapshot_revision: None,
    };
    plan_poll(&state, &input).unwrap()
}

fn empty_log() -> AppliedLog {
    AppliedLog::empty()
}

fn poll_with_snapshot(
    applied: AppliedLog,
    records: &[unifs_sync::RevisionCandidate],
    snapshot: Option<VaultRevision>,
) -> unifs_sync::PollPlan {
    let state = PollState { applied, paused_for_rotation: false };
    let input = PollInput {
        records,
        rotation: RotationObservation::None,
        now: timestamp(1_000),
        poll_interval_ms: 60_000,
        snapshot_revision: snapshot,
    };
    plan_poll(&state, &input).unwrap()
}

#[test]
fn a_gap_with_a_newer_snapshot_requests_a_rebuild() {
    let records = vec![candidate(2, "00000001", 20, "b")];
    let plan = poll_with_snapshot(empty_log(), &records, Some(VaultRevision(5)));
    assert_eq!(
        plan.actions,
        vec![PollAction::Rebuild {
            reason: RebuildReason::SnapshotAhead {
                applied_through: VaultRevision(0),
                snapshot: VaultRevision(5),
            },
        }]
    );
}

#[test]
fn a_gap_without_a_newer_snapshot_stays_idle() {
    let records = vec![candidate(2, "00000001", 20, "b")];
    let plan = poll_with_snapshot(empty_log(), &records, Some(VaultRevision(0)));
    assert!(plan.actions.is_empty());
}

#[test]
fn no_records_produce_no_actions_and_the_next_poll_time() {
    let plan = poll(empty_log(), &[], 1_000);
    assert!(plan.actions.is_empty());
    assert_eq!(plan.next_poll_at, timestamp(61_000));
}

#[test]
fn contiguous_winners_are_applied_in_ascending_order() {
    let records = vec![candidate(2, "00000001", 20, "b"), candidate(1, "00000002", 10, "a")];
    let plan = poll(empty_log(), &records, 1_000);
    assert_eq!(
        plan.actions,
        vec![
            PollAction::Apply { revision: revision(1), name: record_name(1, [0, 0, 0, 2]) },
            PollAction::Apply { revision: revision(2), name: record_name(2, [0, 0, 0, 1]) },
        ]
    );
}

#[test]
fn a_gap_stops_applying_at_the_first_missing_revision() {
    let records = vec![candidate(1, "00000001", 10, "a"), candidate(3, "00000001", 30, "c")];
    let plan = poll(empty_log(), &records, 1_000);
    assert_eq!(plan.actions.len(), 1);
    assert_eq!(
        plan.actions,
        vec![PollAction::Apply { revision: revision(1), name: record_name(1, [0, 0, 0, 1]) }]
    );
}

#[test]
fn already_applied_revisions_are_not_applied_again() {
    let winners = BTreeMap::from([
        (1u64, record_name(1, [0, 0, 0, 1])),
        (2u64, record_name(2, [0, 0, 0, 1])),
    ]);
    let applied = AppliedLog::new(revision(2), winners).unwrap();
    let records = vec![
        candidate(1, "00000001", 10, "a"),
        candidate(2, "00000001", 20, "b"),
        candidate(3, "00000001", 30, "c"),
    ];
    let plan = poll(applied, &records, 1_000);
    assert_eq!(
        plan.actions,
        vec![PollAction::Apply { revision: revision(3), name: record_name(3, [0, 0, 0, 1]) }]
    );
}

#[test]
fn a_losing_duplicate_for_an_applied_revision_is_ignored() {
    let winners = BTreeMap::from([(1u64, record_name(1, [0, 0, 0, 1]))]);
    let applied = AppliedLog::new(revision(1), winners).unwrap();
    let records =
        vec![candidate(1, "00000001", 10, "winner"), candidate(1, "00000002", 20, "loser")];
    let plan = poll(applied, &records, 1_000);
    assert!(plan.actions.is_empty());
}

#[test]
fn applied_log_rejects_a_winner_above_its_applied_through() {
    let winners = BTreeMap::from([(4u64, record_name(4, [0, 0, 0, 1]))]);
    let error = AppliedLog::new(revision(3), winners).unwrap_err();
    assert_eq!(error.code(), "sync.poll.inconsistent");
}

#[test]
fn applied_log_rejects_a_non_contiguous_advance() {
    let mut log = AppliedLog::empty();
    let error = log.record(revision(2), record_name(2, [0, 0, 0, 1])).unwrap_err();
    assert_eq!(error.code(), "sync.poll.out_of_order");
}

#[test]
fn applied_log_rejects_an_unrecorded_revision_below_the_applied_through() {
    let winners = BTreeMap::from([(3u64, record_name(3, [0, 0, 0, 1]))]);
    let mut log = AppliedLog::new(revision(3), winners).unwrap();
    let error = log.record(revision(1), record_name(1, [0, 0, 0, 1])).unwrap_err();
    assert_eq!(error.code(), "sync.poll.out_of_order");
}

#[test]
fn applied_log_advances_contiguously_and_replaces_a_recorded_winner() {
    let mut log = AppliedLog::empty();
    log.record(revision(1), record_name(1, [0, 0, 0, 1])).unwrap();
    log.record(revision(1), record_name(1, [0, 0, 0, 2])).unwrap();
    assert_eq!(log.applied_through(), revision(1));
    assert_eq!(log.winner(revision(1)), Some(record_name(1, [0, 0, 0, 2])));
}

#[test]
fn pruning_drops_winners_at_or_below_the_prune_revision() {
    let mut log = AppliedLog::empty();
    log.record(revision(1), record_name(1, [0, 0, 0, 1])).unwrap();
    log.record(revision(2), record_name(2, [0, 0, 0, 1])).unwrap();
    let pruned = log.prune_below(revision(1));
    assert_eq!(pruned.applied_through(), revision(2));
    assert_eq!(pruned.winner(revision(2)), Some(record_name(2, [0, 0, 0, 1])));
    assert_eq!(pruned.winner(revision(1)), None);
}

#[test]
fn a_revision_above_the_maximum_cannot_advance() {
    let winners = BTreeMap::from([(u64::MAX, record_name(u64::MAX, [0, 0, 0, 1]))]);
    let applied = AppliedLog::new(revision(u64::MAX), winners).unwrap();
    let records = vec![candidate(u64::MAX, "00000001", 10, "a")];
    let plan = poll(applied, &records, 1_000);
    assert!(plan.actions.is_empty());
}

#[test]
fn the_applied_through_revision_is_used_even_with_no_applied_map() {
    let applied = AppliedLog::new(revision(3), BTreeMap::new()).unwrap();
    let records = vec![candidate(4, "00000001", 40, "d")];
    let plan = poll(applied, &records, 1_000);
    assert_eq!(
        plan.actions,
        vec![PollAction::Apply { revision: revision(4), name: record_name(4, [0, 0, 0, 1]) }]
    );
    assert_eq!(plan.next_poll_at, timestamp(61_000));
}

#[test]
fn revision_zero_is_representable() {
    let applied = AppliedLog::new(VaultRevision(0), BTreeMap::new()).unwrap();
    assert_eq!(applied.applied_through(), VaultRevision(0));
}

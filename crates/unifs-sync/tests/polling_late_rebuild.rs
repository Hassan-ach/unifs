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

fn applied(entries: &[(u64, [u8; 4])]) -> AppliedLog {
    let through = entries.iter().map(|(revision, _)| *revision).max().unwrap_or(0);
    let winners = entries
        .iter()
        .map(|(revision, suffix)| (*revision, record_name(*revision, *suffix)))
        .collect::<BTreeMap<_, _>>();
    AppliedLog::new(VaultRevision(through), winners).unwrap()
}

fn poll(applied: AppliedLog, records: &[unifs_sync::RevisionCandidate]) -> unifs_sync::PollPlan {
    let state = PollState { applied, paused_for_rotation: false };
    let input = PollInput {
        records,
        rotation: RotationObservation::None,
        now: timestamp(1_000),
        poll_interval_ms: 1_000,
        snapshot_revision: None,
    };
    plan_poll(&state, &input).unwrap()
}

#[test]
fn a_late_earlier_winner_for_an_applied_revision_forces_a_rebuild() {
    let log = applied(&[(1, [0, 0, 0, 2])]);
    let records =
        vec![candidate(1, "00000002", 20, "applied"), candidate(1, "00000001", 10, "late")];
    let plan = poll(log, &records);
    assert_eq!(
        plan.actions,
        vec![PollAction::Rebuild {
            reason: RebuildReason::LateWinner {
                revision: revision(1),
                applied: record_name(1, [0, 0, 0, 2]),
                arriving: record_name(1, [0, 0, 0, 1]),
            },
        }]
    );
}

#[test]
fn a_late_losing_duplicate_does_not_rebuild() {
    let log = applied(&[(1, [0, 0, 0, 1])]);
    let records =
        vec![candidate(1, "00000001", 10, "applied"), candidate(1, "00000002", 20, "late-loser")];
    let plan = poll(log, &records);
    assert!(plan.actions.is_empty());
}

#[test]
fn the_first_mismatched_revision_is_reported() {
    let log = applied(&[(1, [0, 0, 0, 1]), (2, [0, 0, 0, 1])]);
    let records = vec![
        candidate(1, "00000002", 5, "late-one"),
        candidate(1, "00000001", 10, "applied-one"),
        candidate(2, "00000003", 5, "late-two"),
        candidate(2, "00000001", 10, "applied-two"),
    ];
    let plan = poll(log, &records);
    match &plan.actions[0] {
        PollAction::Rebuild { reason: RebuildReason::LateWinner { revision: at, .. } } => {
            assert_eq!(*at, revision(1));
        }
        other => panic!("expected a rebuild, got {other:?}"),
    }
}

#[test]
fn a_rebuild_suppresses_apply_actions_for_newer_revisions() {
    let log = applied(&[(1, [0, 0, 0, 2])]);
    let records = vec![
        candidate(1, "00000002", 20, "applied"),
        candidate(1, "00000001", 10, "late"),
        candidate(2, "00000001", 30, "next"),
    ];
    let plan = poll(log, &records);
    assert_eq!(plan.actions.len(), 1);
    assert!(matches!(plan.actions[0], PollAction::Rebuild { .. }));
}

#[test]
fn an_applied_revision_absent_from_the_listing_is_not_compared() {
    let log = applied(&[(1, [0, 0, 0, 1])]);
    let records = vec![candidate(2, "00000001", 20, "next")];
    let plan = poll(log, &records);
    assert_eq!(
        plan.actions,
        vec![PollAction::Apply { revision: revision(2), name: record_name(2, [0, 0, 0, 1]) }]
    );
}

#[test]
fn the_same_winner_name_for_an_applied_revision_is_not_a_rebuild() {
    let log = applied(&[(1, [0, 0, 0, 1])]);
    let records = vec![candidate(1, "00000001", 10, "same-name")];
    let plan = poll(log, &records);
    assert!(plan.actions.is_empty());
}

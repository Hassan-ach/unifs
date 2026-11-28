#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use unifs_sync::{
    change_record_candidate, plan_poll, AppliedLog, PollAction, PollInput, PollState,
    RotationObservation,
};

use support::{change_object, record_name, revision, timestamp};

fn candidate(rev: u64, suffix: &str, created: i64, id: &str) -> unifs_sync::RevisionCandidate {
    change_record_candidate(&change_object(rev, suffix, created, id)).unwrap()
}

fn poll(
    paused: bool,
    rotation: RotationObservation,
    records: &[unifs_sync::RevisionCandidate],
) -> unifs_sync::PollPlan {
    let state = PollState { applied: AppliedLog::empty(), paused_for_rotation: paused };
    let input = PollInput {
        records,
        rotation,
        now: timestamp(1_000),
        poll_interval_ms: 1_000,
        snapshot_revision: None,
    };
    plan_poll(&state, &input).unwrap()
}

#[test]
fn a_rotation_started_by_another_device_pauses_synchronization() {
    let records = vec![candidate(1, "00000001", 10, "a")];
    let plan = poll(false, RotationObservation::StartedByOther, &records);
    assert_eq!(plan.actions, vec![PollAction::PauseForRotation]);
}

#[test]
fn an_already_paused_device_stays_paused_without_an_action() {
    let records = vec![candidate(1, "00000001", 10, "a")];
    let plan = poll(true, RotationObservation::StartedByOther, &records);
    assert!(plan.actions.is_empty());
}

#[test]
fn a_paused_device_applies_nothing_while_the_rotation_is_open() {
    let records = vec![candidate(1, "00000001", 10, "a")];
    let plan = poll(true, RotationObservation::None, &records);
    assert!(plan.actions.is_empty());
}

#[test]
fn a_finished_rotation_resumes_with_one_password_request() {
    let records = vec![candidate(1, "00000001", 10, "a")];
    let plan = poll(true, RotationObservation::Finished, &records);
    assert_eq!(plan.actions, vec![PollAction::ResumeAfterRotation { request_password: true }]);
}

#[test]
fn a_finished_rotation_while_running_does_not_request_a_password() {
    let plan = poll(false, RotationObservation::Finished, &[]);
    assert!(plan.actions.is_empty());
}

#[test]
fn a_rotation_started_by_this_device_does_not_pause() {
    let records = vec![candidate(1, "00000001", 10, "a")];
    let plan = poll(false, RotationObservation::StartedBySelf, &records);
    assert_eq!(
        plan.actions,
        vec![PollAction::Apply { revision: revision(1), name: record_name(1, [0, 0, 0, 1]) }]
    );
}

#[test]
fn a_pause_suppresses_apply_actions_in_the_same_poll() {
    let records = vec![candidate(1, "00000001", 10, "a"), candidate(2, "00000001", 20, "b")];
    let plan = poll(false, RotationObservation::StartedByOther, &records);
    assert_eq!(plan.actions.len(), 1);
    assert_eq!(plan.actions[0], PollAction::PauseForRotation);
}

#[test]
fn the_next_poll_time_is_still_returned_while_paused() {
    let plan = poll(true, RotationObservation::None, &[]);
    assert_eq!(plan.next_poll_at, timestamp(2_000));
}

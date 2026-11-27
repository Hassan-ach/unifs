#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use std::sync::Arc;

use unifs_support::Clock;
use unifs_sync::prepare_change_record;
use unifs_testkit::{build_fixed_rng, build_manual_clock};
use unifs_types::{ErrorKind, Timestamp};

use support::{create_file, device, folder, state, state_at};

fn operations() -> Vec<unifs_types::VaultOp> {
    vec![create_file(40, 10, "a.txt")]
}

fn nodes() -> Vec<unifs_types::NodeRecord> {
    vec![folder(1, None, "root"), folder(10, Some(1), "docs")]
}

#[test]
fn the_record_builds_on_the_state_revision_and_reads_the_clock() {
    let clock = build_manual_clock(1_700_000_000_500).unwrap();
    let mut rng = build_fixed_rng(7);
    let intent =
        prepare_change_record(&state(nodes()), device(200), operations(), &clock, &mut rng)
            .unwrap();
    assert_eq!(intent.record.revision, support::revision(6));
    assert_eq!(intent.record.base_revision, support::revision(5));
    assert_eq!(intent.record.created_at, Timestamp { unix_ms: 1_700_000_000_500 });
    assert_eq!(intent.record.device_id, device(200));
    assert_eq!(intent.name.revision(), support::revision(6));
    assert_eq!(intent.record.operations, operations());
}

#[test]
fn the_same_seed_produces_the_same_change_name() {
    let clock = build_manual_clock(1_700_000_000_500).unwrap();
    let first = prepare_change_record(
        &state(nodes()),
        device(200),
        operations(),
        &clock,
        &mut build_fixed_rng(7),
    )
    .unwrap();
    let second = prepare_change_record(
        &state(nodes()),
        device(200),
        operations(),
        &clock,
        &mut build_fixed_rng(7),
    )
    .unwrap();
    assert_eq!(first.name, second.name);
}

#[test]
fn different_seeds_produce_different_change_names() {
    let clock = build_manual_clock(1_700_000_000_500).unwrap();
    let first = prepare_change_record(
        &state(nodes()),
        device(200),
        operations(),
        &clock,
        &mut build_fixed_rng(7),
    )
    .unwrap();
    let second = prepare_change_record(
        &state(nodes()),
        device(200),
        operations(),
        &clock,
        &mut build_fixed_rng(8),
    )
    .unwrap();
    assert_ne!(first.name, second.name);
}

#[test]
fn empty_operations_are_rejected() {
    let clock = build_manual_clock(1_700_000_000_500).unwrap();
    let error = prepare_change_record(
        &state(nodes()),
        device(200),
        Vec::new(),
        &clock,
        &mut build_fixed_rng(7),
    )
    .unwrap_err();
    assert_eq!(error.code(), "sync.commit.empty");
    assert_eq!(error.stable_kind(), ErrorKind::Bug);
}

#[test]
fn the_maximum_revision_cannot_be_advanced() {
    let clock = build_manual_clock(1_700_000_000_500).unwrap();
    let error = prepare_change_record(
        &state_at(u64::MAX, nodes()),
        device(200),
        operations(),
        &clock,
        &mut build_fixed_rng(7),
    )
    .unwrap_err();
    assert_eq!(error.code(), "sync.revision.overflow");
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
}

#[test]
fn a_clock_failure_keeps_the_support_error() {
    struct FailingClock;

    impl Clock for FailingClock {
        fn now(&self) -> Result<Timestamp, unifs_support::Error> {
            Err(unifs_support::Error::invalid_timestamp())
        }
    }

    let error = prepare_change_record(
        &state(nodes()),
        device(200),
        operations(),
        &FailingClock,
        &mut build_fixed_rng(7),
    )
    .unwrap_err();
    assert_eq!(error.code(), "support.clock.invalid_timestamp");
    assert_eq!(error.stable_kind(), ErrorKind::Bug);
}

#[test]
fn an_rng_failure_keeps_the_support_error() {
    let clock = build_manual_clock(1_700_000_000_500).unwrap();
    let mut rng = unifs_testkit::build_failing_rng();
    let error = prepare_change_record(&state(nodes()), device(200), operations(), &clock, &mut rng)
        .unwrap_err();
    assert_eq!(error.code(), "vault.rng.entropy_unavailable");
    assert_eq!(error.stable_kind(), ErrorKind::Bug);
}

#[test]
fn a_shared_clock_reference_is_accepted() {
    let clock = build_manual_clock(1_700_000_000_500).unwrap();
    let shared: Arc<dyn Clock> = Arc::new(clock);
    let intent = prepare_change_record(
        &state(nodes()),
        device(200),
        operations(),
        shared.as_ref(),
        &mut build_fixed_rng(7),
    )
    .unwrap();
    assert_eq!(intent.record.revision, support::revision(6));
}

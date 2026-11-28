#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use proptest::prelude::*;
use unifs_protocol::{Progress, ProgressCoalescer, ProgressUnit, ProtocolError};
use unifs_types::Timestamp;

fn at(unix_ms: i64) -> Timestamp {
    Timestamp { unix_ms }
}

fn progress(completed: u64) -> Progress {
    Progress { completed, total: Some(1000), unit: ProgressUnit::Bytes }
}

#[test]
fn rate_zero_and_above_the_configured_maximum_are_rejected() {
    assert_eq!(ProgressCoalescer::new(0), Err(ProtocolError::InvalidProgressRate));
    assert_eq!(ProgressCoalescer::new(1001), Err(ProtocolError::InvalidProgressRate));
    assert!(ProgressCoalescer::new(1).is_ok());
    assert!(ProgressCoalescer::new(1000).is_ok());
}

#[test]
fn the_first_observation_always_emits() {
    let mut coalescer = ProgressCoalescer::new(10).unwrap();
    assert_eq!(coalescer.max_events_per_second(), 10);
    assert_eq!(coalescer.min_interval_ms(), 100);
    assert_eq!(coalescer.observe(at(0), progress(1)), Some(progress(1)));
}

#[test]
fn observations_inside_one_interval_are_suppressed() {
    let mut coalescer = ProgressCoalescer::new(10).unwrap();
    assert_eq!(coalescer.observe(at(0), progress(1)), Some(progress(1)));
    assert_eq!(coalescer.observe(at(50), progress(2)), None);
    assert_eq!(coalescer.observe(at(99), progress(3)), None);
    assert_eq!(coalescer.observe(at(100), progress(4)), Some(progress(4)));
    assert_eq!(coalescer.observe(at(150), progress(5)), None);
    assert_eq!(coalescer.observe(at(200), progress(6)), Some(progress(6)));
}

#[test]
fn duplicate_instants_are_suppressed_after_the_first() {
    let mut coalescer = ProgressCoalescer::new(1000).unwrap();
    assert_eq!(coalescer.observe(at(7), progress(1)), Some(progress(1)));
    assert_eq!(coalescer.observe(at(7), progress(2)), None);
    assert_eq!(coalescer.observe(at(8), progress(3)), Some(progress(3)));
}

#[test]
fn an_earlier_instant_never_moves_the_recorded_instant_backwards() {
    let mut coalescer = ProgressCoalescer::new(1).unwrap();
    assert_eq!(coalescer.observe(at(1000), progress(1)), Some(progress(1)));
    assert_eq!(coalescer.observe(at(500), progress(2)), None);
    assert_eq!(coalescer.observe(at(1999), progress(3)), None);
    assert_eq!(coalescer.observe(at(2000), progress(4)), Some(progress(4)));
}

#[test]
fn reset_allows_the_next_observation_to_emit_immediately() {
    let mut coalescer = ProgressCoalescer::new(10).unwrap();
    assert_eq!(coalescer.observe(at(0), progress(1)), Some(progress(1)));
    assert_eq!(coalescer.observe(at(1), progress(2)), None);
    coalescer.reset();
    assert_eq!(coalescer.observe(at(1), progress(3)), Some(progress(3)));
}

#[test]
fn the_maximum_rate_uses_a_one_millisecond_interval() {
    let mut coalescer = ProgressCoalescer::new(1000).unwrap();
    assert_eq!(coalescer.observe(at(0), progress(1)), Some(progress(1)));
    assert_eq!(coalescer.observe(at(1), progress(2)), Some(progress(2)));
    assert_eq!(coalescer.observe(at(1), progress(3)), None);
}

proptest! {
    #[test]
    fn emitted_count_is_bounded_by_the_rate(
        rate in 1u32..=1000,
        mut times in prop::collection::vec(0i64..50_000, 1..40),
    ) {
        times.sort_unstable();
        times.dedup();
        let first = *times.first().unwrap();
        let last = *times.last().unwrap();
        let interval = 1000u64 / u64::from(rate);
        let mut coalescer = ProgressCoalescer::new(rate).unwrap();
        let mut emitted = 0u64;
        for time in &times {
            if coalescer.observe(at(*time), progress(emitted)).is_some() {
                emitted += 1;
            }
        }
        let elapsed = u64::try_from(last - first).unwrap();
        prop_assert!(emitted >= 1);
        prop_assert!(emitted <= 1 + elapsed / interval, "rate={rate} emitted={emitted} elapsed={elapsed}");
    }
}

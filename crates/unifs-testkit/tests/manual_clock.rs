#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §4.1, §5.1, §6.1: the manual clock is shared, moveable by signed deltas,
//! and rejects out-of-range instants without moving the current one.

use unifs_support::Clock;
use unifs_testkit::{build_manual_clock, clock_advance, clock_set};

const MAX_MS: i64 = 32_503_680_000_000;

#[test]
fn build_at_zero_and_now_does_not_advance() {
    let clock = build_manual_clock(0).expect("zero is an accepted instant");
    assert_eq!(clock.now().expect("in range").unix_ms, 0);
    assert_eq!(clock.now().expect("in range").unix_ms, 0, "now must not advance");
}

#[test]
fn set_then_now_and_advance_by_zero_one_and_negative_delta() {
    let clock = build_manual_clock(0).expect("zero is accepted");
    clock_set(&clock, 5_000).expect("in range");
    assert_eq!(clock.now().expect("in range").unix_ms, 5_000);

    clock_advance(&clock, 0).expect("advance by zero succeeds");
    assert_eq!(clock.now().expect("in range").unix_ms, 5_000);

    clock_advance(&clock, 1).expect("in range");
    assert_eq!(clock.now().expect("in range").unix_ms, 5_001);

    clock_advance(&clock, -51).expect("negative delta that stays in range");
    assert_eq!(clock.now().expect("in range").unix_ms, 4_950);
}

#[test]
fn clones_observe_one_instant() {
    let clock = build_manual_clock(100).expect("in range");
    let clone = clock.clone();
    clock_advance(&clock, 25).expect("in range");
    assert_eq!(clone.now().expect("in range").unix_ms, 125);
    clock_set(&clone, 1_000).expect("in range");
    assert_eq!(clock.now().expect("in range").unix_ms, 1_000);
}

/// spec §6.3: the manual clock is safe to share, so overlapping advances on
/// clones must all land; no update may be lost between a read and a write.
#[test]
fn concurrent_advances_on_clones_all_land() {
    use std::sync::Arc;
    use std::thread;

    let clock = Arc::new(build_manual_clock(0).expect("zero is an accepted instant"));
    let mut handles = Vec::new();
    for _ in 0..4 {
        let clone = Arc::clone(&clock);
        handles.push(thread::spawn(move || {
            for _ in 0..5_000 {
                clock_advance(&clone, 1).expect("the advance stays in range");
            }
        }));
    }
    for handle in handles {
        handle.join().expect("the advancing thread did not panic");
    }
    assert_eq!(
        clock.now().expect("in range").unix_ms,
        20_000,
        "every concurrent advance on a clone landed"
    );
}

#[test]
fn out_of_range_build_set_and_advance_are_rejected_and_leave_the_clock() {
    assert_eq!(
        build_manual_clock(-1).expect_err("negative instant").code(),
        "support.clock.invalid_timestamp"
    );
    assert_eq!(
        build_manual_clock(MAX_MS + 1).expect_err("past the maximum").code(),
        "support.clock.invalid_timestamp"
    );

    let clock = build_manual_clock(MAX_MS).expect("the maximum is accepted");
    clock_set(&clock, MAX_MS + 1).expect_err("past the maximum");
    clock_set(&clock, -1).expect_err("before the epoch");
    clock_advance(&clock, 1).expect_err("past the maximum");
    assert_eq!(clock.now().expect("unchanged").unix_ms, MAX_MS, "rejected set leaves the instant");

    clock_set(&clock, 0).expect("in range");
    clock_advance(&clock, -1).expect_err("before the epoch");
    clock_advance(&clock, i64::MAX).expect_err("wrapping addition is rejected");
    assert_eq!(clock.now().expect("unchanged").unix_ms, 0, "rejected advance leaves the instant");
}

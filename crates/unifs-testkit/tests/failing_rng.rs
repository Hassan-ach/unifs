#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use unifs_support::Rng;
use unifs_testkit::build_failing_rng;

#[test]
fn zero_length_fill_succeeds() {
    let mut rng = build_failing_rng();
    rng.fill_bytes(&mut []).expect("a zero-length fill is a successful no-op");
}

#[test]
fn non_empty_fill_reports_entropy_failure_and_leaves_the_destination() {
    let mut rng = build_failing_rng();
    let mut dest = [7u8; 12];
    let error = rng.fill_bytes(&mut dest).expect_err("a non-empty fill fails");
    assert_eq!(error.code(), "support.rng.entropy_unavailable");
    assert_eq!(dest, [7u8; 12], "the destination is unchanged");
}

#[test]
fn next_u64_reports_the_same_error() {
    let mut rng = build_failing_rng();
    let error = rng.next_u64().expect_err("next_u64 fails");
    assert_eq!(error.code(), "support.rng.entropy_unavailable");
}

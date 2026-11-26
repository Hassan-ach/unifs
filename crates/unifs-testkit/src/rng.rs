//! Shared fake RNGs (specs/unifs-testkit.md §4.2, §5.2). These are support's
//! `test-util` values; this crate defines no second step and no second generator.

#[cfg(feature = "test-util")]
pub use unifs_support::test_util::{FailingRng, FixedSeedRng};

/// Returns support's fixed-seed RNG at `seed` (spec §4.2). A second sequence is a
/// second build with the same seed.
#[cfg(feature = "test-util")]
#[must_use]
pub fn build_fixed_rng(seed: u64) -> FixedSeedRng {
    FixedSeedRng::new(seed)
}

/// Returns support's failing RNG (spec §4.2).
#[cfg(feature = "test-util")]
#[must_use]
pub fn build_failing_rng() -> FailingRng {
    FailingRng
}

#[cfg(feature = "test-util")]
pub use unifs_support::test_util::{FailingRng, FixedSeedRng};

#[cfg(feature = "test-util")]
#[must_use]
pub fn build_fixed_rng(seed: u64) -> FixedSeedRng {
    FixedSeedRng::new(seed)
}

#[cfg(feature = "test-util")]
#[must_use]
pub fn build_failing_rng() -> FailingRng {
    FailingRng
}

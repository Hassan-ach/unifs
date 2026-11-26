//! Provider contract suite, fixtures, fake clock and RNG (dev-dependency only).
//!
//! Detailed behavior: [specs/unifs-testkit.md](../../specs/unifs-testkit.md).
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod clock;
#[cfg(feature = "test-util")]
mod rng;

pub use clock::{build_manual_clock, clock_advance, clock_set, ManualClock};
#[cfg(feature = "test-util")]
pub use rng::{build_failing_rng, build_fixed_rng, FailingRng, FixedSeedRng};

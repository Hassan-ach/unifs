//! Provider contract suite, fixtures, fake clock and RNG (dev-dependency only).
//!
//! Detailed behavior: [specs/unifs-testkit.md](../../specs/unifs-testkit.md).
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod clock;

pub use clock::{build_manual_clock, clock_advance, clock_set, ManualClock};

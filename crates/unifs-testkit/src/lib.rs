//! Provider contract suite, fixtures, fake clock and RNG (dev-dependency only).
//!
//! Detailed behavior: [specs/unifs-testkit.md](../../specs/unifs-testkit.md).
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod clock;
mod contract;
mod error;
mod input;
mod poll;
mod report;
#[cfg(feature = "test-util")]
mod rng;

pub use clock::{build_manual_clock, clock_advance, clock_set, ManualClock};
pub use contract::run_provider_contract;
pub use error::{kind_of, Error};
pub use input::{ContractInput, PAGE_CAP_MAX, PREFIX_MAX_LEN};
pub use poll::poll_once;
pub use report::{CaseRow, ContractReport, Outcome, Token};
#[cfg(feature = "test-util")]
pub use rng::{build_failing_rng, build_fixed_rng, FailingRng, FixedSeedRng};

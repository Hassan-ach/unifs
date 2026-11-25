//! Clock, Rng, error-kind trait, retry/backoff policy, configuration types.
//!
//! Detailed behavior: [specs/unifs-support.md](../../specs/unifs-support.md).
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod clock;
mod config;
mod error;
mod error_kind;
mod retry;
mod rng;

#[cfg(feature = "test-util")]
pub mod test_util;

pub use clock::{validate_timestamp, Clock};
pub use config::{argon2_bounds, build_config, AppConfig, BoundedU32, ConfigValue};
pub use error::{Error, ErrorContext, ErrorDetail};
pub use error_kind::ErrorKindOf;
pub use retry::{
    backoff_bound, jittered_delay, retry_decision, retry_decision_with_jitter, RetryAction,
    RetryPolicy,
};
pub use rng::Rng;

#[cfg(test)]
mod unit_tests;

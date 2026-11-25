//! Clock, Rng, error-kind trait, retry/backoff policy, configuration types.
//!
//! Detailed behavior: [specs/unifs-support.md](../../specs/unifs-support.md).
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod clock;
mod error;
mod error_kind;
mod rng;

#[cfg(feature = "test-util")]
pub mod test_util;

pub use clock::{validate_timestamp, Clock};
pub use error::{Error, ErrorContext, ErrorDetail};
pub use error_kind::ErrorKindOf;
pub use rng::Rng;

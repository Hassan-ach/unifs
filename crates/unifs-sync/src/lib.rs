#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod error;
mod revision;

pub use error::Error;
pub use revision::{change_record_candidate, select_revision_winner, RevisionCandidate};

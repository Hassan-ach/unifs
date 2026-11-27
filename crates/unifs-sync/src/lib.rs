#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod envelope;
mod error;
mod revision;

pub use envelope::{
    envelope_candidate, resolve_envelope_race, select_envelope, verify_commit, CommitVerification,
    EnvelopeCandidate, EnvelopeHead, EnvelopeLost, EnvelopeResolution,
};
pub use error::Error;
pub use revision::{
    change_record_candidate, resolve_revision_race, select_revision_winner, LostRecord,
    RevisionCandidate, RevisionResolution,
};

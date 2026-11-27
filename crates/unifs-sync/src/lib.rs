#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod commit;
mod envelope;
mod error;
mod name;
mod orphan;
mod polling;
mod projection;
mod rebase;
mod revision;
mod rotation;
mod transfer;

pub use commit::{prepare_change_record, CommitIntent};
pub use envelope::{
    envelope_candidate, resolve_envelope_race, select_envelope, verify_commit, CommitVerification,
    EnvelopeCandidate, EnvelopeHead, EnvelopeLost, EnvelopeResolution,
};
pub use error::Error;
pub use name::{next_free_name, suffixed_name};
pub use orphan::{plan_orphan_scan, OrphanCandidate, OrphanPlan};
pub use polling::{
    plan_poll, AppliedLog, PollAction, PollInput, PollPlan, PollState, RebuildReason,
    RotationObservation,
};
pub use projection::{apply_winner, rebuild_projection, ProjectionPort};
pub use rebase::{rebase, RebaseConflict, RebaseConflictReason, RebasePlan};
pub use revision::{
    change_record_candidate, resolve_revision_race, select_revision_winner, LostRecord,
    RevisionCandidate, RevisionResolution,
};
pub use rotation::{rotation_guard, rotation_pause_required, rotation_phase, RotationPhase};
pub use transfer::upload_object;
pub use transfer::upload_object;

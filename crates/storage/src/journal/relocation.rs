use types::Timestamp;

use super::CrashDecision;
use crate::error::Error;
use crate::ids::OperationId;
use crate::placement::MigrationSegment;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelocationKind {
    Migration,
    Consolidation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelocationState {
    Planned,
    Reserved,
    Copied,
    Verified,
    Committed,
    OldDeleted,
    Done,
    RolledBack,
}

impl RelocationState {
    #[must_use]
    pub fn token(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Reserved => "reserved",
            Self::Copied => "copied",
            Self::Verified => "verified",
            Self::Committed => "committed",
            Self::OldDeleted => "old_deleted",
            Self::Done => "done",
            Self::RolledBack => "rolled_back",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelocationEvent {
    Reserve,
    Copied,
    Verified,
    Committed,
    OldPartsDeleted,
    Finish,
    Rollback,
}

impl RelocationEvent {
    #[must_use]
    pub fn token(self) -> &'static str {
        match self {
            Self::Reserve => "reserve",
            Self::Copied => "copied",
            Self::Verified => "verified",
            Self::Committed => "committed",
            Self::OldPartsDeleted => "old_parts_deleted",
            Self::Finish => "finish",
            Self::Rollback => "rollback",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelocationEffect {
    Reserve,
    CopyParts,
    VerifyCopies,
    CommitVault,
    DeleteOldParts,
    ReleaseReservations,
    Rollback,
    Finish,
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelocationJournal {
    pub operation_id: OperationId,
    pub kind: RelocationKind,
    pub state: RelocationState,
    pub segments: Vec<MigrationSegment>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl RelocationJournal {
    #[must_use]
    pub fn start(
        operation_id: OperationId,
        kind: RelocationKind,
        segments: Vec<MigrationSegment>,
        now: Timestamp,
    ) -> Self {
        Self {
            operation_id,
            kind,
            state: RelocationState::Planned,
            segments,
            created_at: now,
            updated_at: now,
        }
    }

    pub fn apply(
        &mut self,
        event: RelocationEvent,
        now: Timestamp,
    ) -> Result<RelocationEffect, Error> {
        let state = self.state;
        let effect = match (state, event) {
            (RelocationState::Planned, RelocationEvent::Reserve) => {
                self.state = RelocationState::Reserved;
                RelocationEffect::CopyParts
            }
            (RelocationState::Reserved, RelocationEvent::Copied) => {
                self.state = RelocationState::Copied;
                RelocationEffect::VerifyCopies
            }
            (RelocationState::Copied, RelocationEvent::Verified) => {
                self.state = RelocationState::Verified;
                RelocationEffect::CommitVault
            }
            (RelocationState::Verified, RelocationEvent::Committed) => {
                self.state = RelocationState::Committed;
                RelocationEffect::DeleteOldParts
            }
            (RelocationState::Committed, RelocationEvent::OldPartsDeleted) => {
                self.state = RelocationState::OldDeleted;
                RelocationEffect::ReleaseReservations
            }
            (RelocationState::OldDeleted, RelocationEvent::Finish) => {
                self.state = RelocationState::Done;
                RelocationEffect::Finish
            }
            (RelocationState::Planned, RelocationEvent::Rollback)
            | (RelocationState::Reserved, RelocationEvent::Rollback)
            | (RelocationState::Copied, RelocationEvent::Rollback)
            | (RelocationState::Verified, RelocationEvent::Rollback) => {
                self.state = RelocationState::RolledBack;
                RelocationEffect::Rollback
            }
            (_, event) => {
                return Err(Error::InvalidTransition {
                    state: state.token(),
                    event: event.token(),
                });
            }
        };
        self.updated_at = now;
        Ok(effect)
    }

    #[must_use]
    pub fn resume(&self) -> RelocationEffect {
        match self.state {
            RelocationState::Planned => RelocationEffect::Reserve,
            RelocationState::Reserved => RelocationEffect::CopyParts,
            RelocationState::Copied => RelocationEffect::VerifyCopies,
            RelocationState::Verified => RelocationEffect::CommitVault,
            RelocationState::Committed => RelocationEffect::DeleteOldParts,
            RelocationState::OldDeleted => RelocationEffect::ReleaseReservations,
            RelocationState::Done | RelocationState::RolledBack => RelocationEffect::None,
        }
    }

    #[must_use]
    pub fn after_crash(&self) -> CrashDecision {
        match self.state {
            RelocationState::Planned
            | RelocationState::Reserved
            | RelocationState::Copied
            | RelocationState::Verified => CrashDecision::RollBack,
            RelocationState::Committed | RelocationState::OldDeleted => CrashDecision::RollForward,
            RelocationState::Done | RelocationState::RolledBack => CrashDecision::Nothing,
        }
    }
}

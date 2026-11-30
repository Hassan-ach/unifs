use provider_api::ProviderObjectId;
use types::{AccountId, FileId, Timestamp};

use super::CrashDecision;
use crate::error::Error;
use crate::ids::OperationId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletePartLocation {
    pub account_id: AccountId,
    pub provider_object_id: ProviderObjectId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteState {
    Planned,
    MarkedDeleting,
    PartsDeleted,
    NodeRemoved,
    Done,
}

impl DeleteState {
    #[must_use]
    pub fn token(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::MarkedDeleting => "marked_deleting",
            Self::PartsDeleted => "parts_deleted",
            Self::NodeRemoved => "node_removed",
            Self::Done => "done",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteEvent {
    Marked,
    PartsDeleted,
    NodeRemoved,
    Finish,
    Abort,
}

impl DeleteEvent {
    #[must_use]
    pub fn token(self) -> &'static str {
        match self {
            Self::Marked => "marked",
            Self::PartsDeleted => "parts_deleted",
            Self::NodeRemoved => "node_removed",
            Self::Finish => "finish",
            Self::Abort => "abort",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteEffect {
    CommitDeleting,
    DeleteParts,
    CommitRemoval,
    Finish,
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeleteJournal {
    pub operation_id: OperationId,
    pub file_id: FileId,
    pub state: DeleteState,
    pub parts: Vec<DeletePartLocation>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl DeleteJournal {
    #[must_use]
    pub fn start(
        operation_id: OperationId,
        file_id: FileId,
        parts: Vec<DeletePartLocation>,
        now: Timestamp,
    ) -> Self {
        Self {
            operation_id,
            file_id,
            state: DeleteState::Planned,
            parts,
            created_at: now,
            updated_at: now,
        }
    }

    pub fn apply(&mut self, event: DeleteEvent, now: Timestamp) -> Result<DeleteEffect, Error> {
        let state = self.state;
        let effect = match (state, event) {
            (DeleteState::Planned, DeleteEvent::Marked) => {
                self.state = DeleteState::MarkedDeleting;
                DeleteEffect::DeleteParts
            }
            (DeleteState::MarkedDeleting, DeleteEvent::PartsDeleted) => {
                self.state = DeleteState::PartsDeleted;
                DeleteEffect::CommitRemoval
            }
            (DeleteState::PartsDeleted, DeleteEvent::NodeRemoved) => {
                self.state = DeleteState::NodeRemoved;
                DeleteEffect::Finish
            }
            (DeleteState::NodeRemoved, DeleteEvent::Finish) => {
                self.state = DeleteState::Done;
                DeleteEffect::None
            }
            (DeleteState::Planned, DeleteEvent::Abort) => DeleteEffect::None,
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
    pub fn resume(&self) -> DeleteEffect {
        match self.state {
            DeleteState::Planned => DeleteEffect::None,
            DeleteState::MarkedDeleting => DeleteEffect::DeleteParts,
            DeleteState::PartsDeleted => DeleteEffect::CommitRemoval,
            DeleteState::NodeRemoved => DeleteEffect::Finish,
            DeleteState::Done => DeleteEffect::None,
        }
    }

    #[must_use]
    pub fn after_crash(&self) -> CrashDecision {
        match self.state {
            DeleteState::Planned => CrashDecision::Nothing,
            DeleteState::MarkedDeleting | DeleteState::PartsDeleted | DeleteState::NodeRemoved => {
                CrashDecision::RollForward
            }
            DeleteState::Done => CrashDecision::Nothing,
        }
    }
}

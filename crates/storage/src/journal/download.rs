use types::{FileId, Timestamp};

use super::CrashDecision;
use crate::error::Error;
use crate::event::FlagReason;
use crate::ids::OperationId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadState {
    Planned,
    PartsChecked,
    Streaming,
    Verified,
    Done,
    Flagged,
}

impl DownloadState {
    #[must_use]
    pub fn token(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::PartsChecked => "parts_checked",
            Self::Streaming => "streaming",
            Self::Verified => "verified",
            Self::Done => "done",
            Self::Flagged => "flagged",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadEvent {
    PartsChecked,
    StreamStarted,
    Verified,
    Finish,
    Mismatch { reason: FlagReason },
}

impl DownloadEvent {
    #[must_use]
    pub fn token(self) -> &'static str {
        match self {
            Self::PartsChecked => "parts_checked",
            Self::StreamStarted => "stream_started",
            Self::Verified => "verified",
            Self::Finish => "finish",
            Self::Mismatch { .. } => "mismatch",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadEffect {
    CheckMetadata,
    Stream,
    Verify,
    Flag { reason: FlagReason },
    Finish,
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadJournal {
    pub operation_id: OperationId,
    pub file_id: FileId,
    pub state: DownloadState,
    pub total_parts: u32,
    pub checked_parts: u32,
    pub flagged: Option<FlagReason>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl DownloadJournal {
    #[must_use]
    pub fn start(
        operation_id: OperationId,
        file_id: FileId,
        total_parts: u32,
        now: Timestamp,
    ) -> Self {
        Self {
            operation_id,
            file_id,
            state: DownloadState::Planned,
            total_parts,
            checked_parts: 0,
            flagged: None,
            created_at: now,
            updated_at: now,
        }
    }

    pub fn apply(&mut self, event: DownloadEvent, now: Timestamp) -> Result<DownloadEffect, Error> {
        let state = self.state;
        let effect = match (state, event) {
            (DownloadState::Planned, DownloadEvent::PartsChecked) => {
                self.state = DownloadState::PartsChecked;
                self.checked_parts = self.total_parts;
                DownloadEffect::Stream
            }
            (DownloadState::PartsChecked, DownloadEvent::StreamStarted) => {
                self.state = DownloadState::Streaming;
                DownloadEffect::Verify
            }
            (DownloadState::Streaming, DownloadEvent::Verified) => {
                self.state = DownloadState::Verified;
                DownloadEffect::Finish
            }
            (DownloadState::Verified, DownloadEvent::Finish) => {
                self.state = DownloadState::Done;
                DownloadEffect::None
            }
            (DownloadState::Planned, DownloadEvent::Mismatch { reason })
            | (DownloadState::PartsChecked, DownloadEvent::Mismatch { reason })
            | (DownloadState::Streaming, DownloadEvent::Mismatch { reason }) => {
                self.state = DownloadState::Flagged;
                self.flagged = Some(reason);
                DownloadEffect::Flag { reason }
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
    pub fn resume(&self) -> DownloadEffect {
        match self.state {
            DownloadState::Planned => DownloadEffect::CheckMetadata,
            DownloadState::PartsChecked => DownloadEffect::Stream,
            DownloadState::Streaming => DownloadEffect::Stream,
            DownloadState::Verified => DownloadEffect::Finish,
            DownloadState::Done | DownloadState::Flagged => DownloadEffect::None,
        }
    }

    #[must_use]
    pub fn after_crash(&self) -> CrashDecision {
        match self.state {
            DownloadState::Planned | DownloadState::PartsChecked | DownloadState::Streaming => {
                CrashDecision::Resume
            }
            DownloadState::Verified | DownloadState::Done | DownloadState::Flagged => {
                CrashDecision::Nothing
            }
        }
    }
}

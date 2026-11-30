use provider_api::{ProviderObjectId, UploadToken};
use types::{AppHash, FileId, PartStatus, ProviderHash, ProviderTimestamp, Timestamp};

use super::CrashDecision;
use crate::error::Error;
use crate::ids::OperationId;
use crate::placement::PartPlan;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadPartJournal {
    pub plan: PartPlan,
    pub cloud_object_name: Option<types::CloudObjectName>,
    pub token: Option<UploadToken>,
    pub confirmed_offset: u64,
    pub provider_object_id: Option<ProviderObjectId>,
    pub provider_hash: Option<ProviderHash>,
    pub app_hash: Option<AppHash>,
    pub provider_modified_at: Option<ProviderTimestamp>,
    pub status: PartStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadState {
    Planned,
    Reserved,
    Uploading,
    PartsVerified,
    VaultCommitInFlight,
    VaultCommitted,
    Complete,
    RolledBack,
}

impl UploadState {
    #[must_use]
    pub fn token(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Reserved => "reserved",
            Self::Uploading => "uploading",
            Self::PartsVerified => "parts_verified",
            Self::VaultCommitInFlight => "vault_commit_in_flight",
            Self::VaultCommitted => "vault_committed",
            Self::Complete => "complete",
            Self::RolledBack => "rolled_back",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UploadEvent {
    Reserve,
    BeginPart {
        part_index: u32,
        cloud_object_name: types::CloudObjectName,
        token: UploadToken,
    },
    PieceSent {
        part_index: u32,
        confirmed_offset: u64,
    },
    PartFinished {
        part_index: u32,
        provider_object_id: ProviderObjectId,
        provider_hash: Option<ProviderHash>,
        provider_modified_at: ProviderTimestamp,
        app_hash: AppHash,
    },
    PartsVerified,
    VaultCommitStarted {
        record: String,
    },
    VaultCommitted,
    Finish,
    Rollback,
}

impl UploadEvent {
    #[must_use]
    pub fn token(&self) -> &'static str {
        match self {
            Self::Reserve => "reserve",
            Self::BeginPart { .. } => "begin_part",
            Self::PieceSent { .. } => "piece_sent",
            Self::PartFinished { .. } => "part_finished",
            Self::PartsVerified => "parts_verified",
            Self::VaultCommitStarted { .. } => "vault_commit_started",
            Self::VaultCommitted => "vault_committed",
            Self::Finish => "finish",
            Self::Rollback => "rollback",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UploadEffect {
    Reserve,
    UploadPart { part_index: u32 },
    VerifyParts,
    CommitVault,
    ResolveVaultCommit,
    DeleteParts,
    ReleaseReservations,
    Finish,
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadJournal {
    pub operation_id: OperationId,
    pub file_id: FileId,
    pub state: UploadState,
    pub stored_size: u64,
    pub vault_commit_record: Option<String>,
    pub parts: Vec<UploadPartJournal>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl UploadJournal {
    #[must_use]
    pub fn start(
        operation_id: OperationId,
        file_id: FileId,
        plan: &crate::placement::PlacementPlan,
        now: Timestamp,
    ) -> Self {
        let parts = plan
            .parts
            .iter()
            .map(|part| UploadPartJournal {
                plan: part.clone(),
                cloud_object_name: None,
                token: None,
                confirmed_offset: 0,
                provider_object_id: None,
                provider_hash: None,
                app_hash: None,
                provider_modified_at: None,
                status: PartStatus::Pending,
            })
            .collect();
        Self {
            operation_id,
            file_id,
            state: UploadState::Planned,
            stored_size: plan.stored_size,
            vault_commit_record: None,
            parts,
            created_at: now,
            updated_at: now,
        }
    }

    fn part_mut(&mut self, part_index: u32) -> Option<&mut UploadPartJournal> {
        self.parts.iter_mut().find(|part| part.plan.part_index.0 == part_index)
    }

    fn next_unfinished(&self) -> Option<u32> {
        self.parts
            .iter()
            .find(|part| part.provider_object_id.is_none())
            .map(|part| part.plan.part_index.0)
    }

    fn all_finished(&self) -> bool {
        self.parts.iter().all(|part| part.provider_object_id.is_some())
    }

    pub fn apply(&mut self, event: UploadEvent, now: Timestamp) -> Result<UploadEffect, Error> {
        let state = self.state;
        let effect = match (state, event) {
            (UploadState::Planned, UploadEvent::Reserve) => {
                self.state = UploadState::Reserved;
                UploadEffect::Reserve
            }
            (
                UploadState::Reserved,
                UploadEvent::BeginPart { part_index, cloud_object_name, token },
            )
            | (
                UploadState::Uploading,
                UploadEvent::BeginPart { part_index, cloud_object_name, token },
            ) => {
                if self.next_unfinished() != Some(part_index) {
                    return Err(Error::InvalidTransition {
                        state: state.token(),
                        event: "begin_part",
                    });
                }
                let part = self.part_mut(part_index).ok_or(Error::InvalidTransition {
                    state: state.token(),
                    event: "begin_part",
                })?;
                if part.token.is_some() {
                    return Err(Error::InvalidTransition {
                        state: state.token(),
                        event: "begin_part",
                    });
                }
                part.cloud_object_name = Some(cloud_object_name);
                part.token = Some(token);
                part.confirmed_offset = 0;
                self.state = UploadState::Uploading;
                UploadEffect::UploadPart { part_index }
            }
            (UploadState::Uploading, UploadEvent::PieceSent { part_index, confirmed_offset }) => {
                let part = self.part_mut(part_index).ok_or(Error::InvalidTransition {
                    state: state.token(),
                    event: "piece_sent",
                })?;
                if confirmed_offset > part.plan.byte_length {
                    return Err(Error::OffsetMismatch {
                        expected: part.plan.byte_length,
                        actual: confirmed_offset,
                    });
                }
                part.confirmed_offset = confirmed_offset;
                UploadEffect::UploadPart { part_index }
            }
            (
                UploadState::Uploading,
                UploadEvent::PartFinished {
                    part_index,
                    provider_object_id,
                    provider_hash,
                    provider_modified_at,
                    app_hash,
                },
            ) => {
                let part = self.part_mut(part_index).ok_or(Error::InvalidTransition {
                    state: state.token(),
                    event: "part_finished",
                })?;
                if part.confirmed_offset != part.plan.byte_length {
                    return Err(Error::UploadIncomplete {
                        confirmed: part.confirmed_offset,
                        total: part.plan.byte_length,
                    });
                }
                part.provider_object_id = Some(provider_object_id);
                part.provider_hash = provider_hash;
                part.provider_modified_at = Some(provider_modified_at);
                part.app_hash = Some(app_hash);
                part.status = PartStatus::Verified;
                match self.next_unfinished() {
                    Some(next) => UploadEffect::UploadPart { part_index: next },
                    None => UploadEffect::VerifyParts,
                }
            }
            (UploadState::Reserved, UploadEvent::PartsVerified) if self.parts.is_empty() => {
                self.state = UploadState::PartsVerified;
                UploadEffect::CommitVault
            }
            (UploadState::Uploading, UploadEvent::PartsVerified) if self.all_finished() => {
                self.state = UploadState::PartsVerified;
                UploadEffect::CommitVault
            }
            (UploadState::PartsVerified, UploadEvent::VaultCommitStarted { record }) => {
                self.state = UploadState::VaultCommitInFlight;
                self.vault_commit_record = Some(record);
                UploadEffect::CommitVault
            }
            (UploadState::VaultCommitInFlight, UploadEvent::VaultCommitted) => {
                self.state = UploadState::VaultCommitted;
                UploadEffect::ReleaseReservations
            }
            (UploadState::VaultCommitted, UploadEvent::Finish) => {
                self.state = UploadState::Complete;
                UploadEffect::Finish
            }
            (UploadState::Planned, UploadEvent::Rollback)
            | (UploadState::Reserved, UploadEvent::Rollback)
            | (UploadState::Uploading, UploadEvent::Rollback)
            | (UploadState::PartsVerified, UploadEvent::Rollback)
            | (UploadState::VaultCommitInFlight, UploadEvent::Rollback) => {
                self.state = UploadState::RolledBack;
                UploadEffect::DeleteParts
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
    pub fn resume(&self) -> UploadEffect {
        match self.state {
            UploadState::Planned => UploadEffect::Reserve,
            UploadState::Reserved | UploadState::Uploading => match self.next_unfinished() {
                Some(part_index) => UploadEffect::UploadPart { part_index },
                None => UploadEffect::VerifyParts,
            },
            UploadState::PartsVerified => UploadEffect::CommitVault,
            UploadState::VaultCommitInFlight => UploadEffect::ResolveVaultCommit,
            UploadState::VaultCommitted => UploadEffect::ReleaseReservations,
            UploadState::Complete | UploadState::RolledBack => UploadEffect::None,
        }
    }

    #[must_use]
    pub fn after_crash(&self) -> CrashDecision {
        match self.state {
            UploadState::Planned
            | UploadState::Reserved
            | UploadState::Uploading
            | UploadState::PartsVerified => CrashDecision::RollBack,
            UploadState::VaultCommitInFlight => CrashDecision::Resume,
            UploadState::VaultCommitted => CrashDecision::RollForward,
            UploadState::Complete | UploadState::RolledBack => CrashDecision::Nothing,
        }
    }
}

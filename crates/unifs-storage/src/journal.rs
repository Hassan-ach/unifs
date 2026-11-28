use unifs_provider_api::{ProviderObjectId, UploadToken};
use unifs_types::{
    AccountId, AppHash, FileId, PartStatus, ProviderHash, ProviderTimestamp, Timestamp,
};

use crate::error::Error;
use crate::event::FlagReason;
use crate::ids::OperationId;
use crate::placement::{MigrationSegment, PartPlan};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperationKind {
    Upload,
    Download,
    Delete,
    Migration,
    Consolidation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrashDecision {
    RollBack,
    RollForward,
    Resume,
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadPartJournal {
    pub plan: PartPlan,
    pub cloud_object_name: Option<unifs_types::CloudObjectName>,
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
        cloud_object_name: unifs_types::CloudObjectName,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JournalRecord {
    Upload(UploadJournal),
    Download(DownloadJournal),
    Delete(DeleteJournal),
    Relocation(RelocationJournal),
}

impl JournalRecord {
    #[must_use]
    pub fn operation_id(&self) -> &OperationId {
        match self {
            Self::Upload(journal) => &journal.operation_id,
            Self::Download(journal) => &journal.operation_id,
            Self::Delete(journal) => &journal.operation_id,
            Self::Relocation(journal) => &journal.operation_id,
        }
    }

    #[must_use]
    pub fn kind(&self) -> OperationKind {
        match self {
            Self::Upload(_) => OperationKind::Upload,
            Self::Download(_) => OperationKind::Download,
            Self::Delete(_) => OperationKind::Delete,
            Self::Relocation(journal) => match journal.kind {
                RelocationKind::Migration => OperationKind::Migration,
                RelocationKind::Consolidation => OperationKind::Consolidation,
            },
        }
    }

    #[must_use]
    pub fn after_crash(&self) -> CrashDecision {
        match self {
            Self::Upload(journal) => journal.after_crash(),
            Self::Download(journal) => journal.after_crash(),
            Self::Delete(journal) => journal.after_crash(),
            Self::Relocation(journal) => journal.after_crash(),
        }
    }
}

pub trait JournalStore: Send + Sync {
    fn save(&self, record: &JournalRecord) -> Result<(), Error>;

    fn load(&self, operation_id: &OperationId) -> Result<Option<JournalRecord>, Error>;

    fn remove(&self, operation_id: &OperationId) -> Result<(), Error>;

    fn list(&self) -> Result<Vec<JournalRecord>, Error>;
}

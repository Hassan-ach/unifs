use crate::error::Error;
use crate::ids::OperationId;

mod delete;
mod download;
mod relocation;
mod upload;

pub use delete::{DeleteEffect, DeleteEvent, DeleteJournal, DeletePartLocation, DeleteState};
pub use download::{DownloadEffect, DownloadEvent, DownloadJournal, DownloadState};
pub use relocation::{
    RelocationEffect, RelocationEvent, RelocationJournal, RelocationKind, RelocationState,
};
pub use upload::{UploadEffect, UploadEvent, UploadJournal, UploadPartJournal, UploadState};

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

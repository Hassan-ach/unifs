use provider_api::{CancelFlag, MimeType, ObjectInfo};
use support::{Clock, RetryPolicy, Rng};
use types::{AppHash, FileId, ProviderHash, Timestamp};

use crate::error::Error;
use crate::event::{ProgressEvent, ProgressPhase, ProgressSink, RetryControl};
use crate::ids::OperationId;
use crate::journal::{JournalRecord, JournalStore, UploadJournal};
use crate::placement::AccountSpace;
use crate::ports::{CommitSink, CommittedPart};
use crate::reservation::ReservationStore;
use crate::transform::{CryptoTransform, HasherFactory, ObjectProfile};

mod cleanup;
mod control;
mod feed;
mod orchestration;
mod pieces;

pub use cleanup::cleanup_upload;
pub use control::{
    abort_upload, begin_vault_commit, finish_upload, flag_reason_for_error, remaining_upload_parts,
};
pub use orchestration::{resume_part, upload, upload_stream};

pub struct UploadRequest<'a> {
    pub operation_id: OperationId,
    pub file_id: FileId,
    pub profile: ObjectProfile,
    pub key: Option<&'a crypto::SecretKey>,
    pub plaintext: &'a [u8],
    pub mime: &'a MimeType,
    pub accounts: Vec<AccountSpace>,
    pub piece_size: u32,
    pub retry_policy: RetryPolicy,
    pub cancel: &'a CancelFlag,
}

pub struct StreamingUploadRequest<'a> {
    pub operation_id: OperationId,
    pub file_id: FileId,
    pub profile: ObjectProfile,
    pub key: Option<&'a crypto::SecretKey>,
    pub mime: &'a MimeType,
    pub accounts: Vec<AccountSpace>,
    pub piece_size: u32,
    pub retry_policy: RetryPolicy,
    pub cancel: &'a CancelFlag,
}

pub trait PlaintextSource {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, Error>;
}

pub struct SliceSource<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> SliceSource<'a> {
    #[must_use]
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }
}

impl PlaintextSource for SliceSource<'_> {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, Error> {
        let remaining = self.bytes.get(self.position..).ok_or(Error::InvalidLayout)?;
        let length = remaining.len().min(out.len());
        let source = remaining.get(..length).ok_or(Error::InvalidLayout)?;
        let destination = out.get_mut(..length).ok_or(Error::InvalidLayout)?;
        destination.copy_from_slice(source);
        self.position += length;
        Ok(length)
    }
}

pub struct UploadPorts<'a> {
    pub journal: &'a dyn JournalStore,
    pub reservations: &'a dyn ReservationStore,
    pub clock: &'a dyn Clock,
    pub rng: &'a mut dyn Rng,
    pub hasher: &'a dyn HasherFactory,
    pub crypto: &'a dyn CryptoTransform,
    pub commit: &'a dyn CommitSink,
    pub progress: &'a dyn ProgressSink,
    pub retry: &'a dyn RetryControl,
    pub cleanup_retry: &'a dyn RetryControl,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadOutcome {
    pub file_id: FileId,
    pub stored_size: u64,
    pub app_hash: AppHash,
    pub parts: Vec<CommittedPart>,
    pub journal: UploadJournal,
}

pub struct FinishedPart {
    pub info: ObjectInfo,
    pub provider_hash: Option<ProviderHash>,
    pub app_hash: AppHash,
}

pub(super) fn now(clock: &dyn Clock) -> Result<Timestamp, Error> {
    Ok(clock.now()?)
}

pub(super) fn save(store: &dyn JournalStore, journal: &UploadJournal) -> Result<(), Error> {
    store.save(&JournalRecord::Upload(journal.clone()))
}

pub(super) fn emit(
    sink: &dyn ProgressSink,
    operation_id: OperationId,
    phase: ProgressPhase,
    completed: u64,
    total: u64,
) {
    sink.emit(&ProgressEvent {
        operation_id,
        phase,
        completed_bytes: completed,
        total_bytes: total,
    });
}

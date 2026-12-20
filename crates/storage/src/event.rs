use std::future::Future;
use std::pin::Pin;

use types::FileId;

use crate::ids::OperationId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressPhase {
    Planned,
    Reserved,
    Uploading,
    Verifying,
    Downloading,
    Committing,
    Deleting,
    Relocating,
    Done,
    Flagged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgressEvent {
    pub operation_id: OperationId,
    pub phase: ProgressPhase,
    pub completed_bytes: u64,
    pub total_bytes: u64,
}

pub trait ProgressSink {
    fn emit(&self, event: &ProgressEvent);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagReason {
    MetadataMismatch,
    ProviderSizeMismatch,
    ChecksumMismatch,
    AppHashMismatch,
    ObjectMissing,
    DownloadShort,
    DecodeFailed,
}

pub trait FlagSink {
    fn flag(&self, file_id: &FileId, reason: FlagReason);
}

pub struct NoProgress;

impl ProgressSink for NoProgress {
    fn emit(&self, _event: &ProgressEvent) {}
}

pub struct NoFlags;

impl FlagSink for NoFlags {
    fn flag(&self, _file_id: &FileId, _reason: FlagReason) {}
}

pub type RetryFuture<'a> =
    Pin<Box<dyn Future<Output = Result<(), crate::error::Error>> + Send + 'a>>;

pub trait RetryControl {
    fn before_retry(&self, delay_ms: u64) -> RetryFuture<'_>;
}

pub struct NoRetryControl;

impl RetryControl for NoRetryControl {
    fn before_retry(&self, _delay_ms: u64) -> RetryFuture<'_> {
        Box::pin(async { Ok(()) })
    }
}

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod delete;
mod download;
mod error;
mod event;
mod ids;
mod journal;
mod placement;
mod ports;
mod reservation;
mod transform;
mod upload;
mod verify;

pub use delete::{
    delete_objects, finish_delete, resume_delete, DeleteOutcome, DeletePorts, DeleteRequest,
};
pub use download::{
    download, download_to, DownloadOutcome, DownloadPorts, DownloadRequest, DownloadSummary,
    PlaintextSink, VecSink,
};
pub use error::Error;
pub use event::{
    FlagReason, FlagSink, NoFlags, NoProgress, NoRetryControl, ProgressEvent, ProgressPhase,
    ProgressSink, RetryControl,
};
pub use ids::{octet_stream_mime, random_object_name, ObjectNames, OperationId};
pub use journal::{
    CrashDecision, DeleteEffect, DeleteEvent, DeleteJournal, DeletePartLocation, DeleteState,
    DownloadEffect, DownloadEvent, DownloadJournal, DownloadState, JournalRecord, JournalStore,
    OperationKind, RelocationEffect, RelocationEvent, RelocationJournal, RelocationKind,
    RelocationState, UploadEffect, UploadEvent, UploadJournal, UploadPartJournal, UploadState,
};
pub use placement::{
    plan_consolidation, plan_migration, plan_placement, AccountCapacity, AccountSpace,
    MigrationPart, MigrationPlan, MigrationSegment, PartPlan, PlacementPlan,
};
pub use ports::{decide_retry, plan_retry, CommitSink, CommittedPart, Providers, StorageChange};
pub use reservation::{
    aggregate_plan, reconcile_reservations, release_plan, reserve_plan, stale_reservations,
    Reservation, ReservationStore,
};
pub use transform::{
    hash_bytes, Blake3HasherFactory, ContainerTransform, CryptoTransform, EncodeRequest,
    HasherFactory, ObjectDecoder, ObjectEncoder, ObjectProfile, StoredHasher, StoredRange,
};
pub use upload::{
    abort_upload, begin_vault_commit, finish_upload, flag_reason_for_error, remaining_upload_parts,
    resume_part, upload, upload_stream, FinishedPart, PlaintextSource, SliceSource,
    StreamingUploadRequest, UploadOutcome, UploadPorts, UploadRequest,
};
pub use verify::{
    md5_hash, plan_download_ranges, validate_part_plans, validate_part_records,
    verify_part_metadata, verify_uploaded_part, DownloadRange, Md5Hasher,
};

pub use unifs_provider_api::{
    AccountInfo, ByteRange, CancelFlag, Capabilities, DownloadBody, LocationKind, MimeType,
    ObjectInfo, ObjectName, ProviderObjectId, QuotaState, StorageProvider, UploadSession,
    UploadToken,
};
pub use unifs_support::{Clock, RetryAction, RetryPolicy, Rng};
pub use unifs_types::{
    AccountId, AccountStatus, AppHash, CloudObjectName, EncryptionMode, FileId, KeyVersion,
    NodeStatus, PartIndex, PartRecord, PartStatus, ProviderHash, ProviderTimestamp, Timestamp,
};

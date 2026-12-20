#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{
    account_id, block_on, factory, file_id, known, timestamp, MemoryJournal, MemoryReservations,
    RecordingCommit, RecordingFlags, RecordingProgress, RecordingRetry, TestClock, TestRng,
};

use provider_api::{ByteRange, CancelFlag, LocationKind, QuotaState, StorageProvider};
use storage::{
    delete_objects, download, octet_stream_mime, random_object_name, resume_delete, resume_part,
    upload, AppHash, Blake3HasherFactory, ContainerTransform, DeleteEvent, DeleteJournal,
    DeletePartLocation, DeletePorts, DeleteRequest, DownloadPorts, DownloadRequest, DownloadState,
    EncryptionMode, Error, FlagReason, HasherFactory, JournalRecord, JournalStore, KeyVersion,
    ObjectProfile, OperationId, PartIndex, PartPlan, PartRecord, PartStatus, PlacementPlan,
    RetryPolicy, StorageChange, StoredHasher, UploadEvent, UploadJournal, UploadPorts,
    UploadRequest, UploadState,
};
use support::{AppConfig, Clock};
use types::{FileId, ProviderObjectId};

fn policy() -> RetryPolicy {
    RetryPolicy::from(&AppConfig::defaults())
}
fn plain_profile(id: FileId, size: u64) -> ObjectProfile {
    ObjectProfile {
        file_id: id,
        key_version: KeyVersion(1),
        encryption_mode: EncryptionMode::Plain,
        segment_size: 4,
        plaintext_size: size,
    }
}
fn encrypted_profile(id: FileId, size: u64) -> ObjectProfile {
    ObjectProfile {
        file_id: id,
        key_version: KeyVersion(1),
        encryption_mode: EncryptionMode::Encrypted,
        segment_size: 4,
        plaintext_size: size,
    }
}
fn part_records(file: FileId, parts: &[storage::CommittedPart]) -> Vec<PartRecord> {
    parts
        .iter()
        .map(|part| PartRecord {
            file_id: file,
            part_index: part.part_index,
            byte_offset: part.byte_offset,
            byte_length: part.byte_length,
            account_id: part.account_id,
            provider_object_id: part.provider_object_id.clone(),
            cloud_object_name: part.cloud_object_name,
            provider_hash: part.provider_hash.clone(),
            app_hash: Some(part.app_hash.clone()),
            provider_modified_at: part.provider_modified_at.clone(),
            status: PartStatus::Verified,
        })
        .collect()
}
fn providers(entries: Vec<(&dyn StorageProvider, types::AccountId)>) -> storage::Providers<'_> {
    storage::Providers::new(entries.into_iter().map(|(provider, id)| (id, provider)).collect())
}
#[allow(clippy::too_many_arguments)]
fn run_upload(
    providers: &storage::Providers<'_>,
    file: FileId,
    operation: OperationId,
    profile: ObjectProfile,
    key: Option<&crypto::SecretKey>,
    plaintext: &[u8],
    accounts: Vec<storage::AccountSpace>,
    piece_size: u32,
    commit: RecordingCommit,
) -> Result<Uploaded, Error> {
    let journal = MemoryJournal::new();
    let reservations = MemoryReservations::new();
    let progress = RecordingProgress::new();
    let clock = TestClock::new(1_700_000_000_000);
    let mut rng = TestRng::new(11);
    let retry = RecordingRetry::new();
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let mime = octet_stream_mime().expect("mime");
    let retry_policy = policy();
    let mut outcome = block_on(upload(
        UploadRequest {
            operation_id: operation,
            file_id: file,
            profile,
            key,
            plaintext,
            mime: &mime,
            accounts,
            piece_size,
            retry_policy,
            cancel: &CancelFlag::new(),
        },
        UploadPorts {
            journal: &journal,
            reservations: &reservations,
            clock: &clock,
            rng: &mut rng,
            hasher: &hasher,
            crypto: &crypto,
            commit: &commit,
            progress: &progress,
            retry: &retry,
            cleanup_retry: &retry,
        },
        providers,
    ))?;
    assert_eq!(outcome.journal.state, UploadState::PartsVerified);
    assert!(!reservations.rows().is_empty());
    let at = clock.now().expect("clock");
    storage::begin_vault_commit(
        &mut outcome.journal,
        "change-00000000000000000001-00000000".to_owned(),
        &journal,
        at,
    )?;
    storage::finish_upload(&mut outcome.journal, &journal, &reservations, at)?;
    assert_eq!(outcome.journal.state, UploadState::Complete);
    assert!(reservations.rows().is_empty());
    Ok(Uploaded { outcome, journal, reservations, commit })
}

#[path = "pipeline/pipeline_download.rs"]
mod pipeline_download;
#[path = "pipeline/pipeline_encrypted.rs"]
mod pipeline_encrypted;
#[path = "pipeline/pipeline_recovery.rs"]
mod pipeline_recovery;
#[path = "pipeline/pipeline_upload.rs"]
mod pipeline_upload;

struct Uploaded {
    outcome: storage::UploadOutcome,
    journal: MemoryJournal,
    reservations: MemoryReservations,
    commit: RecordingCommit,
}

struct WrongHasher;

struct WrongStoredHasher;

impl StoredHasher for WrongStoredHasher {
    fn update(&mut self, _bytes: &[u8]) {}

    fn finish(self: Box<Self>) -> AppHash {
        AppHash { digest: vec![0u8; 32] }
    }
}

impl HasherFactory for WrongHasher {
    fn hasher(&self) -> Box<dyn StoredHasher> {
        Box::new(WrongStoredHasher)
    }
}

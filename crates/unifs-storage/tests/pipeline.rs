#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{
    account_id, block_on, factory, file_id, known, timestamp, MemoryJournal, MemoryReservations,
    RecordingCommit, RecordingFlags, RecordingProgress, RecordingRetry, TestClock, TestRng,
};

use unifs_provider_api::{ByteRange, CancelFlag, LocationKind, QuotaState, StorageProvider};
use unifs_storage::{
    delete_objects, download, octet_stream_mime, random_object_name, resume_delete, resume_part,
    upload, AppHash, Blake3HasherFactory, ContainerTransform, DeleteEvent, DeleteJournal,
    DeletePartLocation, DeletePorts, DeleteRequest, DownloadPorts, DownloadRequest, DownloadState,
    EncryptionMode, Error, FlagReason, HasherFactory, JournalRecord, JournalStore, KeyVersion,
    ObjectProfile, OperationId, PartIndex, PartPlan, PartRecord, PartStatus, PlacementPlan,
    RetryPolicy, StorageChange, StoredHasher, UploadEvent, UploadJournal, UploadPorts,
    UploadRequest, UploadState,
};
use unifs_support::{AppConfig, Clock};
use unifs_types::{FileId, ProviderObjectId};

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

fn part_records(file: FileId, parts: &[unifs_storage::CommittedPart]) -> Vec<PartRecord> {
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

fn providers(
    entries: Vec<(&dyn StorageProvider, unifs_types::AccountId)>,
) -> unifs_storage::Providers<'_> {
    unifs_storage::Providers::new(
        entries.into_iter().map(|(provider, id)| (id, provider)).collect(),
    )
}

struct Uploaded {
    outcome: unifs_storage::UploadOutcome,
    journal: MemoryJournal,
    reservations: MemoryReservations,
    commit: RecordingCommit,
}

#[allow(clippy::too_many_arguments)]
fn run_upload(
    providers: &unifs_storage::Providers<'_>,
    file: FileId,
    operation: OperationId,
    profile: ObjectProfile,
    key: Option<&unifs_crypto::SecretKey>,
    plaintext: &[u8],
    accounts: Vec<unifs_storage::AccountSpace>,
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
        },
        providers,
    ))?;
    assert_eq!(outcome.journal.state, UploadState::PartsVerified);
    assert!(!reservations.rows().is_empty());
    let at = clock.now().expect("clock");
    unifs_storage::begin_vault_commit(
        &mut outcome.journal,
        "change-00000000000000000001-00000000".to_owned(),
        &journal,
        at,
    )?;
    unifs_storage::finish_upload(&mut outcome.journal, &journal, &reservations, at)?;
    assert_eq!(outcome.journal.state, UploadState::Complete);
    assert!(reservations.rows().is_empty());
    Ok(Uploaded { outcome, journal, reservations, commit })
}

#[test]
fn upload_splits_across_accounts_and_verifies_each_part() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let first = common::authorize(&factory);
    let second = common::authorize(&factory);
    let first_id = account_id("00000000-0000-0000-0000-000000000001");
    let second_id = account_id("00000000-0000-0000-0000-000000000002");
    let providers =
        providers(vec![(first.provider.as_ref(), first_id), (second.provider.as_ref(), second_id)]);
    let file = file_id("10000000-0000-0000-0000-000000000001");
    let operation = OperationId::from_bytes([1u8; 16]);
    let plaintext = b"hello world";
    let uploaded = run_upload(
        &providers,
        file,
        operation,
        plain_profile(file, 11),
        None,
        plaintext,
        vec![
            known("00000000-0000-0000-0000-000000000001", 7),
            known("00000000-0000-0000-0000-000000000002", 4),
        ],
        4,
        RecordingCommit::new(),
    )
    .expect("upload");

    assert_eq!(uploaded.outcome.parts.len(), 2);
    assert_eq!(uploaded.outcome.stored_size, 11);
    let total: u64 = uploaded.outcome.parts.iter().map(|part| part.byte_length).sum();
    assert_eq!(total, 11);
    assert!(uploaded.reservations.rows().is_empty());
    match uploaded.journal.records().first().expect("journal") {
        JournalRecord::Upload(journal) => assert_eq!(journal.state, UploadState::Complete),
        other => panic!("unexpected record: {other:?}"),
    }
    let changes = uploaded.commit.changes();
    assert_eq!(changes.len(), 1);
    match &changes[0] {
        StorageChange::Upload { parts, stored_size, .. } => {
            assert_eq!(*stored_size, 11);
            assert_eq!(parts, &uploaded.outcome.parts);
        }
        other => panic!("unexpected change: {other:?}"),
    }
    for part in &uploaded.outcome.parts {
        let provider = if part.account_id == first_id {
            first.provider.as_ref()
        } else {
            second.provider.as_ref()
        };
        let info = block_on(provider.stat(&part.provider_object_id)).expect("stat");
        assert_eq!(info.size, part.byte_length);
        let start = usize::try_from(part.byte_offset).expect("start");
        let end = usize::try_from(part.byte_offset + part.byte_length).expect("end");
        let expected = unifs_storage::md5_hash(&plaintext[start..end]);
        assert_eq!(info.checksum, Some(expected));
    }
}

#[test]
fn download_round_trips_plain_and_range_reads() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let account = common::authorize(&factory);
    let id = account_id("00000000-0000-0000-0000-000000000001");
    let providers = providers(vec![(account.provider.as_ref(), id)]);
    let file = file_id("10000000-0000-0000-0000-000000000001");
    let uploaded = run_upload(
        &providers,
        file,
        OperationId::from_bytes([1u8; 16]),
        plain_profile(file, 11),
        None,
        b"hello world",
        vec![known("00000000-0000-0000-0000-000000000001", 100)],
        4,
        RecordingCommit::new(),
    )
    .expect("upload");
    let parts = part_records(file, &uploaded.outcome.parts);
    let journal = MemoryJournal::new();
    let clock = TestClock::new(1_700_000_001_000);
    let mut rng = TestRng::new(12);
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let progress = RecordingProgress::new();
    let flags = RecordingFlags::new();
    let retry = RecordingRetry::new();
    let outcome = block_on(download(
        DownloadRequest {
            operation_id: OperationId::from_bytes([2u8; 16]),
            file_id: file,
            profile: plain_profile(file, 11),
            key: None,
            parts: &parts,
            range: None,
            chunk_size: 4,
            retry_policy: policy(),
        },
        DownloadPorts {
            journal: &journal,
            clock: &clock,
            rng: &mut rng,
            hasher: &hasher,
            crypto: &crypto,
            progress: &progress,
            flags: &flags,
            retry: &retry,
        },
        &providers,
    ))
    .expect("download");
    assert_eq!(outcome.plaintext, b"hello world");
    assert!(outcome.flagged.is_none());
    assert!(flags.flags.lock().expect("flags").is_empty());

    let range_outcome = block_on(download(
        DownloadRequest {
            operation_id: OperationId::from_bytes([3u8; 16]),
            file_id: file,
            profile: plain_profile(file, 11),
            key: None,
            parts: &parts,
            range: Some(ByteRange { start: 2, max_len: 3 }),
            chunk_size: 4,
            retry_policy: policy(),
        },
        DownloadPorts {
            journal: &journal,
            clock: &clock,
            rng: &mut rng,
            hasher: &hasher,
            crypto: &crypto,
            progress: &progress,
            flags: &flags,
            retry: &retry,
        },
        &providers,
    ))
    .expect("range download");
    assert_eq!(range_outcome.plaintext, b"llo");
}

#[test]
fn download_flags_metadata_mismatch_without_deleting() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let account = common::authorize(&factory);
    let id = account_id("00000000-0000-0000-0000-000000000001");
    let providers = providers(vec![(account.provider.as_ref(), id)]);
    let file = file_id("10000000-0000-0000-0000-000000000001");
    let uploaded = run_upload(
        &providers,
        file,
        OperationId::from_bytes([1u8; 16]),
        plain_profile(file, 11),
        None,
        b"hello world",
        vec![known("00000000-0000-0000-0000-000000000001", 100)],
        4,
        RecordingCommit::new(),
    )
    .expect("upload");
    let part = &uploaded.outcome.parts[0];
    factory
        .modify_object(&account.credentials, &part.provider_object_id, b"changed")
        .expect("modify");
    let journal = MemoryJournal::new();
    let clock = TestClock::new(1_700_000_002_000);
    let mut rng = TestRng::new(13);
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let progress = RecordingProgress::new();
    let flags = RecordingFlags::new();
    let retry = RecordingRetry::new();
    let parts = part_records(file, &uploaded.outcome.parts);
    let outcome = block_on(download(
        DownloadRequest {
            operation_id: OperationId::from_bytes([4u8; 16]),
            file_id: file,
            profile: plain_profile(file, 11),
            key: None,
            parts: &parts,
            range: None,
            chunk_size: 4,
            retry_policy: policy(),
        },
        DownloadPorts {
            journal: &journal,
            clock: &clock,
            rng: &mut rng,
            hasher: &hasher,
            crypto: &crypto,
            progress: &progress,
            flags: &flags,
            retry: &retry,
        },
        &providers,
    ))
    .expect("download");
    assert_eq!(outcome.flagged, Some(FlagReason::ProviderSizeMismatch));
    assert_eq!(flags.flags.lock().expect("flags").len(), 1);
    let info = block_on(account.provider.stat(&part.provider_object_id)).expect("still present");
    assert_eq!(info.size, 7);
    match journal.records().first().expect("journal") {
        JournalRecord::Download(journal) => assert_eq!(journal.state, DownloadState::Flagged),
        other => panic!("unexpected record: {other:?}"),
    }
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

#[test]
fn download_flags_an_application_hash_mismatch() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let account = common::authorize(&factory);
    let id = account_id("00000000-0000-0000-0000-000000000001");
    let providers = providers(vec![(account.provider.as_ref(), id)]);
    let file = file_id("10000000-0000-0000-0000-000000000001");
    let uploaded = run_upload(
        &providers,
        file,
        OperationId::from_bytes([1u8; 16]),
        plain_profile(file, 11),
        None,
        b"hello world",
        vec![known("00000000-0000-0000-0000-000000000001", 100)],
        4,
        RecordingCommit::new(),
    )
    .expect("upload");
    let parts = part_records(file, &uploaded.outcome.parts);
    let journal = MemoryJournal::new();
    let clock = TestClock::new(1_700_000_003_000);
    let mut rng = TestRng::new(14);
    let hasher = WrongHasher;
    let crypto = ContainerTransform;
    let progress = RecordingProgress::new();
    let flags = RecordingFlags::new();
    let retry = RecordingRetry::new();
    let outcome = block_on(download(
        DownloadRequest {
            operation_id: OperationId::from_bytes([5u8; 16]),
            file_id: file,
            profile: plain_profile(file, 11),
            key: None,
            parts: &parts,
            range: None,
            chunk_size: 4,
            retry_policy: policy(),
        },
        DownloadPorts {
            journal: &journal,
            clock: &clock,
            rng: &mut rng,
            hasher: &hasher,
            crypto: &crypto,
            progress: &progress,
            flags: &flags,
            retry: &retry,
        },
        &providers,
    ))
    .expect("download");
    assert_eq!(outcome.flagged, Some(FlagReason::AppHashMismatch));
}

#[test]
fn encrypted_upload_and_range_download_authenticate_covering_segments() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let account = common::authorize(&factory);
    let id = account_id("00000000-0000-0000-0000-000000000001");
    let providers = providers(vec![(account.provider.as_ref(), id)]);
    let file = file_id("10000000-0000-0000-0000-000000000001");
    let key = unifs_crypto::SecretKey::from_bytes([9u8; 32]);
    let uploaded = run_upload(
        &providers,
        file,
        OperationId::from_bytes([1u8; 16]),
        encrypted_profile(file, 11),
        Some(&key),
        b"hello world",
        vec![known("00000000-0000-0000-0000-000000000001", 1000)],
        4,
        RecordingCommit::new(),
    )
    .expect("upload");
    assert_eq!(uploaded.outcome.parts.len(), 1);
    assert!(uploaded.outcome.stored_size > 11);
    let parts = part_records(file, &uploaded.outcome.parts);
    let journal = MemoryJournal::new();
    let clock = TestClock::new(1_700_000_004_000);
    let mut rng = TestRng::new(15);
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let progress = RecordingProgress::new();
    let flags = RecordingFlags::new();
    let retry = RecordingRetry::new();
    let full = block_on(download(
        DownloadRequest {
            operation_id: OperationId::from_bytes([6u8; 16]),
            file_id: file,
            profile: encrypted_profile(file, 11),
            key: Some(&key),
            parts: &parts,
            range: None,
            chunk_size: 4,
            retry_policy: policy(),
        },
        DownloadPorts {
            journal: &journal,
            clock: &clock,
            rng: &mut rng,
            hasher: &hasher,
            crypto: &crypto,
            progress: &progress,
            flags: &flags,
            retry: &retry,
        },
        &providers,
    ))
    .expect("download");
    assert_eq!(full.plaintext, b"hello world");
    assert!(full.flagged.is_none());

    let ranged = block_on(download(
        DownloadRequest {
            operation_id: OperationId::from_bytes([7u8; 16]),
            file_id: file,
            profile: encrypted_profile(file, 11),
            key: Some(&key),
            parts: &parts,
            range: Some(ByteRange { start: 2, max_len: 3 }),
            chunk_size: 4,
            retry_policy: policy(),
        },
        DownloadPorts {
            journal: &journal,
            clock: &clock,
            rng: &mut rng,
            hasher: &hasher,
            crypto: &crypto,
            progress: &progress,
            flags: &flags,
            retry: &retry,
        },
        &providers,
    ))
    .expect("range");
    assert_eq!(ranged.plaintext, b"llo");
}

#[test]
fn an_encrypted_range_download_fetches_only_covering_bytes() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let account = common::authorize(&factory);
    let id = account_id("00000000-0000-0000-0000-000000000001");
    let providers = providers(vec![(account.provider.as_ref(), id)]);
    let file = file_id("10000000-0000-0000-0000-000000000001");
    let key = unifs_crypto::SecretKey::from_bytes([9u8; 32]);
    let plaintext: Vec<u8> = (0..40).map(|index| (index % 251) as u8).collect();
    let uploaded = run_upload(
        &providers,
        file,
        OperationId::from_bytes([1u8; 16]),
        encrypted_profile(file, 40),
        Some(&key),
        &plaintext,
        vec![known("00000000-0000-0000-0000-000000000001", 1000)],
        4,
        RecordingCommit::new(),
    )
    .expect("upload");
    let stored_size = uploaded.outcome.stored_size;
    let parts = part_records(file, &uploaded.outcome.parts);
    let journal = MemoryJournal::new();
    let clock = TestClock::new(1_700_000_005_000);
    let mut rng = TestRng::new(16);
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let progress = RecordingProgress::new();
    let flags = RecordingFlags::new();
    let retry = RecordingRetry::new();
    let ranged = block_on(download(
        DownloadRequest {
            operation_id: OperationId::from_bytes([8u8; 16]),
            file_id: file,
            profile: encrypted_profile(file, 40),
            key: Some(&key),
            parts: &parts,
            range: Some(ByteRange { start: 9, max_len: 5 }),
            chunk_size: 4,
            retry_policy: policy(),
        },
        DownloadPorts {
            journal: &journal,
            clock: &clock,
            rng: &mut rng,
            hasher: &hasher,
            crypto: &crypto,
            progress: &progress,
            flags: &flags,
            retry: &retry,
        },
        &providers,
    ))
    .expect("range");
    assert_eq!(ranged.plaintext, &plaintext[9..14]);

    let opens = factory.download_opens(&account.credentials).expect("opens");
    assert!(!opens.is_empty());
    let requested: u64 = opens
        .iter()
        .map(|(_, range)| range.as_ref().expect("every open names a range").max_len)
        .sum();
    assert!(
        requested < stored_size,
        "a range download must not fetch the whole object: requested {requested} of {stored_size}"
    );
    assert!(
        opens
            .iter()
            .any(|(_, range)| range.is_some_and(|range| range.start == 0 && range.max_len == 57)),
        "the header must be fetched separately"
    );
}

#[test]
fn upload_retries_after_a_partial_piece_failure() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let account = common::authorize(&factory);
    factory.arm_fail_after_upload(&account.credentials, 2).expect("arm");
    let id = account_id("00000000-0000-0000-0000-000000000001");
    let providers = providers(vec![(account.provider.as_ref(), id)]);
    let file = file_id("10000000-0000-0000-0000-000000000001");
    let uploaded = run_upload(
        &providers,
        file,
        OperationId::from_bytes([1u8; 16]),
        plain_profile(file, 6),
        None,
        b"abcdef",
        vec![known("00000000-0000-0000-0000-000000000001", 100)],
        4,
        RecordingCommit::new(),
    )
    .expect("upload");
    assert_eq!(uploaded.outcome.parts.len(), 1);
    let info = block_on(account.provider.stat(&uploaded.outcome.parts[0].provider_object_id))
        .expect("stat");
    assert_eq!(info.size, 6);
}

#[test]
fn failed_commit_rolls_back_objects_and_reservations() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let account = common::authorize(&factory);
    let id = account_id("00000000-0000-0000-0000-000000000001");
    let providers = providers(vec![(account.provider.as_ref(), id)]);
    let file = file_id("10000000-0000-0000-0000-000000000001");
    let result = run_upload(
        &providers,
        file,
        OperationId::from_bytes([1u8; 16]),
        plain_profile(file, 6),
        None,
        b"abcdef",
        vec![known("00000000-0000-0000-0000-000000000001", 100)],
        4,
        RecordingCommit::failing(),
    );
    assert!(matches!(result, Err(Error::CommitFailed)));

    let journal = MemoryJournal::new();
    let reservations = MemoryReservations::new();
    let progress = RecordingProgress::new();
    let clock = TestClock::new(1_700_000_000_000);
    let mut rng = TestRng::new(20);
    let retry = RecordingRetry::new();
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let mime = octet_stream_mime().expect("mime");
    let commit = RecordingCommit::failing();
    let outcome = block_on(upload(
        UploadRequest {
            operation_id: OperationId::from_bytes([13u8; 16]),
            file_id: file,
            profile: plain_profile(file, 6),
            key: None,
            plaintext: b"abcdef",
            mime: &mime,
            accounts: vec![known("00000000-0000-0000-0000-000000000001", 100)],
            piece_size: 4,
            retry_policy: policy(),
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
        },
        &providers,
    ));
    assert!(matches!(outcome, Err(Error::CommitFailed)));
    assert!(reservations.rows().is_empty());
    match journal.records().first().expect("journal") {
        JournalRecord::Upload(journal) => {
            assert_eq!(journal.state, UploadState::RolledBack);
            let object = journal.parts[0].provider_object_id.clone().expect("recorded object");
            assert!(block_on(account.provider.stat(&object)).is_err());
        }
        other => panic!("unexpected record: {other:?}"),
    }
}

#[test]
fn delete_is_idempotent_and_removes_remote_objects() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let account = common::authorize(&factory);
    let id = account_id("00000000-0000-0000-0000-000000000001");
    let providers = providers(vec![(account.provider.as_ref(), id)]);
    let file = file_id("10000000-0000-0000-0000-000000000001");
    let uploaded = run_upload(
        &providers,
        file,
        OperationId::from_bytes([1u8; 16]),
        plain_profile(file, 11),
        None,
        b"hello world",
        vec![known("00000000-0000-0000-0000-000000000001", 100)],
        4,
        RecordingCommit::new(),
    )
    .expect("upload");
    let parts: Vec<DeletePartLocation> = uploaded
        .outcome
        .parts
        .iter()
        .map(|part| DeletePartLocation {
            account_id: part.account_id,
            provider_object_id: part.provider_object_id.clone(),
        })
        .collect();
    let object = uploaded.outcome.parts[0].provider_object_id.clone();
    let journal = MemoryJournal::new();
    let clock = TestClock::new(1_700_000_005_000);
    let mut rng = TestRng::new(16);
    let commit = RecordingCommit::new();
    let progress = RecordingProgress::new();
    let retry = RecordingRetry::new();
    let outcome = block_on(delete_objects(
        DeleteRequest {
            operation_id: OperationId::from_bytes([8u8; 16]),
            file_id: file,
            parts: parts.clone(),
            retry_policy: policy(),
        },
        DeletePorts {
            journal: &journal,
            clock: &clock,
            rng: &mut rng,
            commit: &commit,
            progress: &progress,
            retry: &retry,
        },
        &providers,
    ))
    .expect("delete");
    assert_eq!(outcome.deleted_parts, 1);
    assert!(block_on(account.provider.stat(&object)).is_err());

    let again = block_on(delete_objects(
        DeleteRequest {
            operation_id: OperationId::from_bytes([9u8; 16]),
            file_id: file,
            parts,
            retry_policy: policy(),
        },
        DeletePorts {
            journal: &journal,
            clock: &clock,
            rng: &mut rng,
            commit: &commit,
            progress: &progress,
            retry: &retry,
        },
        &providers,
    ))
    .expect("delete again");
    assert_eq!(again.deleted_parts, 1);
    assert_eq!(commit.changes().len(), 4);
}

#[test]
fn resume_delete_rolls_forward_from_a_persisted_state() {
    let file = file_id("10000000-0000-0000-0000-000000000001");
    let operation = OperationId::from_bytes([12u8; 16]);
    let store = MemoryJournal::new();
    let mut journal = DeleteJournal::start(operation, file, Vec::new(), timestamp(0));
    journal.apply(DeleteEvent::Marked, timestamp(1)).expect("marked");
    store.save(&JournalRecord::Delete(journal)).expect("save");
    let clock = TestClock::new(1_700_000_008_000);
    let mut rng = TestRng::new(19);
    let commit = RecordingCommit::new();
    let progress = RecordingProgress::new();
    let retry = RecordingRetry::new();
    let empty = unifs_storage::Providers::new(Vec::new());
    let outcome = block_on(resume_delete(
        operation,
        policy(),
        DeletePorts {
            journal: &store,
            clock: &clock,
            rng: &mut rng,
            commit: &commit,
            progress: &progress,
            retry: &retry,
        },
        &empty,
    ))
    .expect("resume delete");
    assert_eq!(outcome.deleted_parts, 0);
    assert_eq!(commit.changes().len(), 1);
    let mut journal = outcome.journal;
    unifs_storage::finish_delete(&mut journal, &store, clock.now().expect("clock"))
        .expect("finish delete");
    match store.records().first().expect("journal") {
        JournalRecord::Delete(journal) => {
            assert_eq!(journal.state, unifs_storage::DeleteState::Done)
        }
        other => panic!("unexpected record: {other:?}"),
    }
}

#[test]
fn resume_from_the_confirmed_offset_finishes_the_object() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let account = common::authorize(&factory);
    let id = account_id("00000000-0000-0000-0000-000000000001");
    let clock = TestClock::new(1_700_000_006_000);
    let mut rng = TestRng::new(17);
    let retry = RecordingRetry::new();
    let hasher = Blake3HasherFactory;
    let progress = RecordingProgress::new();
    let journal_store = MemoryJournal::new();
    let location =
        block_on(account.provider.ensure_location(LocationKind::Data)).expect("location");
    let names = random_object_name(&mut rng).expect("name");
    let mime = octet_stream_mime().expect("mime");
    let mut session = block_on(account.provider.begin_upload(&location, &names.provider, 6, &mime))
        .expect("begin");
    let cancel = CancelFlag::new();
    let confirmed = block_on(session.send_piece(0, b"abc", &cancel)).expect("piece");
    assert_eq!(confirmed, 3);
    let token = session.token().clone();
    drop(session);

    let file = file_id("10000000-0000-0000-0000-000000000001");
    let part =
        PartPlan { part_index: PartIndex(0), byte_offset: 0, byte_length: 6, account_id: id };
    let plan = PlacementPlan { stored_size: 6, parts: vec![part.clone()] };
    let mut journal =
        UploadJournal::start(OperationId::from_bytes([10u8; 16]), file, &plan, timestamp(0));
    journal.apply(UploadEvent::Reserve, timestamp(1)).expect("reserve");
    journal
        .apply(
            UploadEvent::BeginPart {
                part_index: 0,
                cloud_object_name: names.cloud,
                token: token.clone(),
            },
            timestamp(2),
        )
        .expect("begin");
    journal
        .apply(UploadEvent::PieceSent { part_index: 0, confirmed_offset: 3 }, timestamp(3))
        .expect("piece");

    let finished = block_on(resume_part(
        account.provider.as_ref(),
        &token,
        3,
        &part,
        b"abcdef",
        2,
        &policy(),
        &mut rng,
        &retry,
        &mut journal,
        &journal_store,
        &progress,
        OperationId::from_bytes([10u8; 16]),
        6,
        &clock,
        &hasher,
    ))
    .expect("resume");
    assert_eq!(finished.info.size, 6);
    assert_eq!(journal.parts[0].confirmed_offset, 6);
    let object_id = ProviderObjectId::parse_bytes(&finished.info.provider_object_id).expect("id");
    let info = block_on(account.provider.stat(&object_id)).expect("stat");
    assert_eq!(info.size, 6);
}

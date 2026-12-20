#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{
    account_id, block_on, factory, file_id, known, MemoryJournal, MemoryReservations,
    RecordingCommit, RecordingFlags, RecordingProgress, RecordingRetry, TestClock, TestRng,
};

use provider_api::{CancelFlag, QuotaState, StorageProvider};
use storage::{
    download_to, octet_stream_mime, upload, upload_stream, AccountSpace, Blake3HasherFactory,
    ContainerTransform, DownloadPorts, DownloadRequest, EncryptionMode, Error, ObjectProfile,
    OperationId, PartRecord, PlaintextSink, PlaintextSource, RetryPolicy, StreamingUploadRequest,
    UploadOutcome, UploadPorts, UploadRequest,
};
use support::AppConfig;
use types::{FileId, KeyVersion};

fn policy() -> RetryPolicy {
    RetryPolicy::from(&AppConfig::defaults())
}

fn profile(id: FileId, mode: EncryptionMode, size: u64) -> ObjectProfile {
    ObjectProfile {
        file_id: id,
        key_version: KeyVersion(1),
        encryption_mode: mode,
        segment_size: 4,
        plaintext_size: size,
    }
}

fn upload_stream_result(
    fixture: &Fixture,
    file: FileId,
    operation: OperationId,
    profile: ObjectProfile,
    key: Option<&crypto::SecretKey>,
    source: &mut dyn PlaintextSource,
    piece_size: u32,
) -> Result<UploadOutcome, Error> {
    let journal = MemoryJournal::new();
    let reservations = MemoryReservations::new();
    let progress = RecordingProgress::new();
    let clock = TestClock::new(1_700_000_000_000);
    let mut rng = TestRng::new(11);
    let retry = RecordingRetry::new();
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let mime = octet_stream_mime().expect("mime");
    let providers = storage::Providers::new(vec![(
        fixture.account_id,
        fixture.provider.as_ref() as &dyn StorageProvider,
    )]);
    block_on(upload_stream(
        StreamingUploadRequest {
            operation_id: operation,
            file_id: file,
            profile,
            key,
            mime: &mime,
            accounts: fixture.spaces.clone(),
            piece_size,
            retry_policy: policy(),
            cancel: &CancelFlag::new(),
        },
        source,
        UploadPorts {
            journal: &journal,
            reservations: &reservations,
            clock: &clock,
            rng: &mut rng,
            hasher: &hasher,
            crypto: &crypto,
            commit: &RecordingCommit::new(),
            progress: &progress,
            retry: &retry,
            cleanup_retry: &retry,
        },
        &providers,
    ))
}

struct ChunkedSource {
    bytes: Vec<u8>,
    position: usize,
    step: usize,
    largest_request: usize,
}

impl ChunkedSource {
    fn new(bytes: &[u8], step: usize) -> Self {
        Self { bytes: bytes.to_vec(), position: 0, step, largest_request: 0 }
    }
}

impl PlaintextSource for ChunkedSource {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, Error> {
        self.largest_request = self.largest_request.max(out.len());
        let remaining = self.bytes.len().saturating_sub(self.position);
        let length = remaining.min(out.len()).min(self.step);
        let end = self.position + length;
        out.get_mut(..length)
            .ok_or(Error::InvalidLayout)?
            .copy_from_slice(self.bytes.get(self.position..end).ok_or(Error::InvalidLayout)?);
        self.position = end;
        Ok(length)
    }
}

struct CountingSink {
    bytes: Vec<u8>,
    largest_write: usize,
    fail_after: Option<usize>,
    writes: usize,
}

impl CountingSink {
    fn new(fail_after: Option<usize>) -> Self {
        Self { bytes: Vec::new(), largest_write: 0, fail_after, writes: 0 }
    }
}

impl PlaintextSink for CountingSink {
    fn write(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.writes += 1;
        if self.fail_after.is_some_and(|limit| self.writes > limit) {
            return Err(Error::SinkFailed);
        }
        self.largest_write = self.largest_write.max(bytes.len());
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }
}

struct Fixture {
    account_id: types::AccountId,
    provider: Box<dyn StorageProvider>,
    spaces: Vec<AccountSpace>,
}

fn fixture(seed: u64) -> Fixture {
    let factory = factory(seed, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let account = common::authorize(&factory);
    let id = account_id("00000000-0000-0000-0000-000000000001");
    Fixture {
        account_id: id,
        provider: account.provider,
        spaces: vec![known("00000000-0000-0000-0000-000000000001", 10_000)],
    }
}

fn run_buffered(
    fixture: &Fixture,
    file: FileId,
    operation: OperationId,
    profile: ObjectProfile,
    key: Option<&crypto::SecretKey>,
    plaintext: &[u8],
    piece_size: u32,
) -> UploadOutcome {
    let journal = MemoryJournal::new();
    let reservations = MemoryReservations::new();
    let progress = RecordingProgress::new();
    let clock = TestClock::new(1_700_000_000_000);
    let mut rng = TestRng::new(11);
    let retry = RecordingRetry::new();
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let mime = octet_stream_mime().expect("mime");
    let providers = storage::Providers::new(vec![(
        fixture.account_id,
        fixture.provider.as_ref() as &dyn StorageProvider,
    )]);
    block_on(upload(
        UploadRequest {
            operation_id: operation,
            file_id: file,
            profile,
            key,
            plaintext,
            mime: &mime,
            accounts: fixture.spaces.clone(),
            piece_size,
            retry_policy: policy(),
            cancel: &CancelFlag::new(),
        },
        UploadPorts {
            journal: &journal,
            reservations: &reservations,
            clock: &clock,
            rng: &mut rng,
            hasher: &hasher,
            crypto: &crypto,
            commit: &RecordingCommit::new(),
            progress: &progress,
            retry: &retry,
            cleanup_retry: &retry,
        },
        &providers,
    ))
    .expect("buffered upload")
}

fn run_streamed(
    fixture: &Fixture,
    file: FileId,
    operation: OperationId,
    profile: ObjectProfile,
    key: Option<&crypto::SecretKey>,
    source: &mut dyn PlaintextSource,
    piece_size: u32,
) -> UploadOutcome {
    let journal = MemoryJournal::new();
    let reservations = MemoryReservations::new();
    let progress = RecordingProgress::new();
    let clock = TestClock::new(1_700_000_000_000);
    let mut rng = TestRng::new(11);
    let retry = RecordingRetry::new();
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let mime = octet_stream_mime().expect("mime");
    let providers = storage::Providers::new(vec![(
        fixture.account_id,
        fixture.provider.as_ref() as &dyn StorageProvider,
    )]);
    block_on(upload_stream(
        StreamingUploadRequest {
            operation_id: operation,
            file_id: file,
            profile,
            key,
            mime: &mime,
            accounts: fixture.spaces.clone(),
            piece_size,
            retry_policy: policy(),
            cancel: &CancelFlag::new(),
        },
        source,
        UploadPorts {
            journal: &journal,
            reservations: &reservations,
            clock: &clock,
            rng: &mut rng,
            hasher: &hasher,
            crypto: &crypto,
            commit: &RecordingCommit::new(),
            progress: &progress,
            retry: &retry,
            cleanup_retry: &retry,
        },
        &providers,
    ))
    .expect("streamed upload")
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
            status: types::PartStatus::Verified,
        })
        .collect()
}

#[test]
fn a_chunked_source_produces_the_same_object_as_the_buffered_upload() {
    let plaintext: Vec<u8> = (0..37u8).collect();
    let file = file_id("10000000-0000-0000-0000-000000000001");
    for mode in [EncryptionMode::Plain, EncryptionMode::Encrypted] {
        let key = crypto::SecretKey::from_bytes([0x42; 32]);
        let key_ref = (mode == EncryptionMode::Encrypted).then_some(&key);
        let buffered_fixture = fixture(1);
        let buffered = run_buffered(
            &buffered_fixture,
            file,
            OperationId::from_bytes([1u8; 16]),
            profile(file, mode, plaintext.len() as u64),
            key_ref,
            &plaintext,
            8,
        );
        let streamed_fixture = fixture(2);
        let mut source = ChunkedSource::new(&plaintext, 3);
        let streamed = run_streamed(
            &streamed_fixture,
            file,
            OperationId::from_bytes([1u8; 16]),
            profile(file, mode, plaintext.len() as u64),
            key_ref,
            &mut source,
            8,
        );
        assert_eq!(streamed.stored_size, buffered.stored_size, "{mode:?}");
        assert_eq!(streamed.app_hash, buffered.app_hash, "{mode:?}");
        assert_eq!(streamed.parts.len(), buffered.parts.len(), "{mode:?}");
        assert!(source.largest_request <= 8, "{mode:?}");
    }
}

#[test]
fn an_oversized_streamed_source_fails_instead_of_draining_the_whole_suffix() {
    let plaintext: Vec<u8> = (0..37u8).collect();
    let oversized: Vec<u8> = (0..200u8).collect();
    let file = file_id("10000000-0000-0000-0000-000000000004");
    let key = crypto::SecretKey::from_bytes([0x45; 32]);
    let fixture = fixture(5);
    let mut source = ChunkedSource::new(&oversized, 5);
    let result = upload_stream_result(
        &fixture,
        file,
        OperationId::from_bytes([6u8; 16]),
        profile(file, EncryptionMode::Encrypted, plaintext.len() as u64),
        Some(&key),
        &mut source,
        8,
    );
    assert_eq!(result.unwrap_err(), Error::InvalidLayout);
}

#[test]
fn a_streamed_download_writes_the_plaintext_in_bounded_chunks() {
    let plaintext: Vec<u8> = (0..37u8).collect();
    let file = file_id("10000000-0000-0000-0000-000000000002");
    let key = crypto::SecretKey::from_bytes([0x43; 32]);
    let fixture = fixture(3);
    let mut source = ChunkedSource::new(&plaintext, 5);
    let uploaded = run_streamed(
        &fixture,
        file,
        OperationId::from_bytes([2u8; 16]),
        profile(file, EncryptionMode::Encrypted, plaintext.len() as u64),
        Some(&key),
        &mut source,
        8,
    );
    let parts = part_records(file, &uploaded.parts);
    let journal = MemoryJournal::new();
    let clock = TestClock::new(1_700_000_003_000);
    let mut rng = TestRng::new(12);
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let progress = RecordingProgress::new();
    let flags = RecordingFlags::new();
    let retry = RecordingRetry::new();
    let providers = storage::Providers::new(vec![(
        fixture.account_id,
        fixture.provider.as_ref() as &dyn StorageProvider,
    )]);
    let mut sink = CountingSink::new(None);
    let summary = block_on(download_to(
        DownloadRequest {
            operation_id: OperationId::from_bytes([3u8; 16]),
            file_id: file,
            profile: profile(file, EncryptionMode::Encrypted, plaintext.len() as u64),
            key: Some(&key),
            parts: &parts,
            range: None,
            chunk_size: 16,
            retry_policy: policy(),
            cancel: &CancelFlag::new(),
        },
        &mut sink,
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
    .expect("streamed download");
    assert_eq!(sink.bytes, plaintext);
    assert_eq!(summary.plaintext_len, plaintext.len() as u64);
    assert!(summary.flagged.is_none());
    assert!(sink.largest_write <= 16);
}

#[test]
fn a_failing_sink_stops_the_download_instead_of_flagging_the_file() {
    let plaintext: Vec<u8> = (0..37u8).collect();
    let file = file_id("10000000-0000-0000-0000-000000000003");
    let key = crypto::SecretKey::from_bytes([0x44; 32]);
    let fixture = fixture(4);
    let mut source = ChunkedSource::new(&plaintext, 5);
    let uploaded = run_streamed(
        &fixture,
        file,
        OperationId::from_bytes([4u8; 16]),
        profile(file, EncryptionMode::Encrypted, plaintext.len() as u64),
        Some(&key),
        &mut source,
        8,
    );
    let parts = part_records(file, &uploaded.parts);
    let journal = MemoryJournal::new();
    let clock = TestClock::new(1_700_000_004_000);
    let mut rng = TestRng::new(13);
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let progress = RecordingProgress::new();
    let flags = RecordingFlags::new();
    let retry = RecordingRetry::new();
    let providers = storage::Providers::new(vec![(
        fixture.account_id,
        fixture.provider.as_ref() as &dyn StorageProvider,
    )]);
    let mut sink = CountingSink::new(Some(0));
    let result = block_on(download_to(
        DownloadRequest {
            operation_id: OperationId::from_bytes([5u8; 16]),
            file_id: file,
            profile: profile(file, EncryptionMode::Encrypted, plaintext.len() as u64),
            key: Some(&key),
            parts: &parts,
            range: None,
            chunk_size: 16,
            retry_policy: policy(),
            cancel: &CancelFlag::new(),
        },
        &mut sink,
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
    ));
    assert_eq!(result.unwrap_err(), Error::SinkFailed);
    assert!(flags.flags.lock().expect("flags").is_empty());
}

struct CancellingSource {
    inner: ChunkedSource,
    cancel: CancelFlag,
}

impl PlaintextSource for CancellingSource {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, Error> {
        let read = self.inner.read(out)?;
        self.cancel.set();
        Ok(read)
    }
}

struct CancellingSink {
    inner: CountingSink,
    cancel: CancelFlag,
}

impl PlaintextSink for CancellingSink {
    fn write(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.inner.write(bytes)?;
        self.cancel.set();
        Ok(())
    }
}

const PLAINTEXT_SIZE: u64 = 37;

fn try_streamed(
    fixture: &Fixture,
    file: FileId,
    operation: OperationId,
    source: &mut dyn PlaintextSource,
    cancel: &CancelFlag,
) -> (Result<UploadOutcome, Error>, MemoryJournal, MemoryReservations, RecordingCommit) {
    let journal = MemoryJournal::new();
    let reservations = MemoryReservations::new();
    let progress = RecordingProgress::new();
    let clock = TestClock::new(1_700_000_000_000);
    let mut rng = TestRng::new(11);
    let retry = RecordingRetry::new();
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let mime = octet_stream_mime().expect("mime");
    let providers = storage::Providers::new(vec![(
        fixture.account_id,
        fixture.provider.as_ref() as &dyn StorageProvider,
    )]);
    let commit = RecordingCommit::new();
    let outcome = block_on(upload_stream(
        StreamingUploadRequest {
            operation_id: operation,
            file_id: file,
            profile: profile(file, EncryptionMode::Plain, PLAINTEXT_SIZE),
            key: None,
            mime: &mime,
            accounts: fixture.spaces.clone(),
            piece_size: 8,
            retry_policy: policy(),
            cancel,
        },
        source,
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
        &providers,
    ));
    (outcome, journal, reservations, commit)
}

fn try_download(
    fixture: &Fixture,
    file: FileId,
    operation: OperationId,
    parts: &[PartRecord],
    sink: &mut dyn PlaintextSink,
    cancel: &CancelFlag,
) -> (Result<storage::DownloadSummary, Error>, MemoryJournal, RecordingFlags) {
    let journal = MemoryJournal::new();
    let clock = TestClock::new(1_700_000_003_000);
    let mut rng = TestRng::new(12);
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let progress = RecordingProgress::new();
    let flags = RecordingFlags::new();
    let retry = RecordingRetry::new();
    let providers = storage::Providers::new(vec![(
        fixture.account_id,
        fixture.provider.as_ref() as &dyn StorageProvider,
    )]);
    let result = block_on(download_to(
        DownloadRequest {
            operation_id: operation,
            file_id: file,
            profile: profile(file, EncryptionMode::Plain, PLAINTEXT_SIZE),
            key: None,
            parts,
            range: None,
            chunk_size: 8,
            retry_policy: policy(),
            cancel,
        },
        sink,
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
    ));
    (result, journal, flags)
}

fn uploaded_parts(
    fixture: &Fixture,
    file: FileId,
    operation: OperationId,
    plaintext: &[u8],
) -> Vec<PartRecord> {
    let uploaded = run_streamed(
        fixture,
        file,
        operation,
        profile(file, EncryptionMode::Plain, plaintext.len() as u64),
        None,
        &mut ChunkedSource::new(plaintext, 8),
        8,
    );
    part_records(file, &uploaded.parts)
}

#[test]
fn a_pre_cancelled_upload_returns_cancelled_without_touching_the_journal() {
    let plaintext: Vec<u8> = (0..37u8).collect();
    let file = file_id("10000000-0000-0000-0000-000000000001");
    let fixture = fixture(6);
    let cancel = CancelFlag::new();
    cancel.set();
    let mut source = ChunkedSource::new(&plaintext, 8);
    let (result, journal, reservations, commit) =
        try_streamed(&fixture, file, OperationId::from_bytes([6u8; 16]), &mut source, &cancel);
    assert_eq!(result.expect_err("cancelled"), Error::Cancelled);
    assert!(journal.records().is_empty());
    assert!(reservations.rows().is_empty());
    assert!(commit.changes().is_empty());
}

#[test]
fn a_mid_upload_cancel_stops_at_the_next_piece_boundary() {
    let plaintext: Vec<u8> = (0..37u8).collect();
    let file = file_id("10000000-0000-0000-0000-000000000001");
    let fixture = fixture(7);
    let cancel = CancelFlag::new();
    let mut source =
        CancellingSource { inner: ChunkedSource::new(&plaintext, 8), cancel: cancel.clone() };
    let (result, journal, _, commit) =
        try_streamed(&fixture, file, OperationId::from_bytes([7u8; 16]), &mut source, &cancel);
    assert_eq!(result.expect_err("cancelled"), Error::Cancelled);
    assert!(commit.changes().is_empty());
    match journal.records().first().expect("journal") {
        storage::JournalRecord::Upload(saved) => {
            assert_ne!(saved.state, storage::UploadState::Complete);
            assert!(saved.parts.iter().all(|part| part.provider_object_id.is_none()));
        }
        other => panic!("unexpected record: {other:?}"),
    }
}

#[test]
fn a_pre_cancelled_download_returns_cancelled_before_opening_a_part() {
    let plaintext: Vec<u8> = (0..37u8).collect();
    let file = file_id("10000000-0000-0000-0000-000000000002");
    let fixture = fixture(8);
    let parts = uploaded_parts(&fixture, file, OperationId::from_bytes([8u8; 16]), &plaintext);
    let cancel = CancelFlag::new();
    cancel.set();
    let mut sink = CountingSink::new(None);
    let (result, journal, _) = try_download(
        &fixture,
        file,
        OperationId::from_bytes([9u8; 16]),
        &parts,
        &mut sink,
        &cancel,
    );
    assert_eq!(result.expect_err("cancelled"), Error::Cancelled);
    assert!(journal.records().is_empty());
    assert!(sink.bytes.is_empty());
}

#[test]
fn a_mid_download_cancel_stops_before_the_next_chunk() {
    let plaintext: Vec<u8> = (0..37u8).collect();
    let file = file_id("10000000-0000-0000-0000-000000000002");
    let fixture = fixture(1);
    let parts = uploaded_parts(&fixture, file, OperationId::from_bytes([10u8; 16]), &plaintext);
    let cancel = CancelFlag::new();
    let mut sink = CancellingSink { inner: CountingSink::new(None), cancel: cancel.clone() };
    let (result, journal, _) = try_download(
        &fixture,
        file,
        OperationId::from_bytes([11u8; 16]),
        &parts,
        &mut sink,
        &cancel,
    );
    assert_eq!(result.expect_err("cancelled"), Error::Cancelled);
    assert!(!sink.inner.bytes.is_empty());
    assert!(sink.inner.bytes.len() < plaintext.len());
    match journal.records().first().expect("journal") {
        storage::JournalRecord::Download(saved) => {
            assert_ne!(saved.state, storage::DownloadState::Done);
        }
        other => panic!("unexpected record: {other:?}"),
    }
}

struct FailingSource {
    bytes: Vec<u8>,
    position: usize,
    fail_at: usize,
    cancel: Option<CancelFlag>,
}

impl FailingSource {
    fn new(bytes: &[u8], fail_at: usize) -> Self {
        Self { bytes: bytes.to_vec(), position: 0, fail_at, cancel: None }
    }

    fn cancelling(bytes: &[u8], fail_at: usize, cancel: CancelFlag) -> Self {
        Self { cancel: Some(cancel), ..Self::new(bytes, fail_at) }
    }
}

impl PlaintextSource for FailingSource {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, Error> {
        if self.position >= self.fail_at {
            if let Some(cancel) = &self.cancel {
                cancel.set();
            }
            return Err(Error::SourceFailed);
        }
        let remaining = self.bytes.len().saturating_sub(self.position);
        let length = remaining.min(out.len());
        let end = self.position + length;
        out.get_mut(..length)
            .ok_or(Error::InvalidLayout)?
            .copy_from_slice(self.bytes.get(self.position..end).ok_or(Error::InvalidLayout)?);
        self.position = end;
        Ok(length)
    }
}

fn providers_for<'a>(accounts: &'a [common::Authorized], ids: &[&str]) -> storage::Providers<'a> {
    storage::Providers::new(
        accounts
            .iter()
            .zip(ids)
            .map(|(account, id)| {
                (account_id(id), account.provider.as_ref() as &dyn StorageProvider)
            })
            .collect(),
    )
}

fn last_upload_record(journal: &MemoryJournal) -> storage::UploadJournal {
    match journal.records().pop() {
        Some(storage::JournalRecord::Upload(saved)) => saved,
        other => panic!("unexpected record: {other:?}"),
    }
}

fn unfinished_session(
    journal: &storage::UploadJournal,
) -> (types::AccountId, storage::UploadToken) {
    journal
        .parts
        .iter()
        .find(|part| part.provider_object_id.is_none())
        .and_then(|part| part.token.clone().map(|token| (part.plan.account_id, token)))
        .expect("unfinished part session")
}

fn assert_missing(provider: &dyn StorageProvider, object: &types::ProviderObjectId) {
    let error = block_on(provider.stat(object)).expect_err("object is gone");
    assert_eq!(error.code(), "provider.stat.not_found");
}

struct RollbackRun {
    result: Result<UploadOutcome, Error>,
    journal: MemoryJournal,
    reservations: MemoryReservations,
    cleanup: RecordingRetry,
}

fn run_rollback(
    providers: &storage::Providers<'_>,
    spaces: Vec<AccountSpace>,
    source: &mut dyn PlaintextSource,
    plaintext_size: u64,
    cancel: &CancelFlag,
    commit: RecordingCommit,
) -> RollbackRun {
    let journal = MemoryJournal::new();
    let reservations = MemoryReservations::new();
    let progress = RecordingProgress::new();
    let clock = TestClock::new(1_700_000_000_000);
    let mut rng = TestRng::new(11);
    let retry = RecordingRetry::new();
    let cleanup = RecordingRetry::new();
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let mime = octet_stream_mime().expect("mime");
    let file = file_id("10000000-0000-0000-0000-000000000009");
    let result = block_on(upload_stream(
        StreamingUploadRequest {
            operation_id: OperationId::from_bytes([21u8; 16]),
            file_id: file,
            profile: profile(file, EncryptionMode::Plain, plaintext_size),
            key: None,
            mime: &mime,
            accounts: spaces,
            piece_size: 8,
            retry_policy: policy(),
            cancel,
        },
        source,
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
            cleanup_retry: &cleanup,
        },
        providers,
    ));
    RollbackRun { result, journal, reservations, cleanup }
}

#[test]
fn rollback_deletes_every_completed_part() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let accounts =
        vec![common::authorize(&factory), common::authorize(&factory), common::authorize(&factory)];
    let ids = [
        "00000000-0000-0000-0000-000000000001",
        "00000000-0000-0000-0000-000000000002",
        "00000000-0000-0000-0000-000000000003",
    ];
    let providers = providers_for(&accounts, &ids);
    let spaces = ids.iter().map(|id| known(id, 20)).collect();
    let plaintext: Vec<u8> = (0..50u8).collect();
    let mut source = FailingSource::new(&plaintext, 40);
    let run = run_rollback(
        &providers,
        spaces,
        &mut source,
        50,
        &CancelFlag::new(),
        RecordingCommit::new(),
    );
    assert!(matches!(run.result, Err(Error::SourceFailed)));
    let saved = last_upload_record(&run.journal);
    assert_eq!(saved.state, storage::UploadState::RolledBack);
    let completed: Vec<_> =
        saved.parts.iter().filter(|part| part.provider_object_id.is_some()).collect();
    assert_eq!(completed.len(), 2);
    for part in completed {
        let provider = providers.get(&part.plan.account_id).expect("provider");
        assert_missing(provider, part.provider_object_id.as_ref().expect("object"));
    }
    assert!(run.reservations.rows().is_empty());
}

#[test]
fn a_transient_delete_failure_is_retried_by_the_cleanup_retry_control() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let account = common::authorize(&factory);
    let id = "00000000-0000-0000-0000-000000000001";
    factory
        .arm_failure(&account.credentials, "delete_object", "provider.transient", None)
        .expect("arm delete");
    let accounts = [account];
    let providers = providers_for(&accounts, &[id]);
    let mut source = ChunkedSource::new(b"abcdef", 8);
    let run = run_rollback(
        &providers,
        vec![known(id, 100)],
        &mut source,
        6,
        &CancelFlag::new(),
        RecordingCommit::failing(),
    );
    assert!(matches!(run.result, Err(Error::CommitFailed)));
    assert!(!run.cleanup.delays().is_empty());
    let saved = last_upload_record(&run.journal);
    assert_eq!(saved.state, storage::UploadState::RolledBack);
    let object = saved.parts[0].provider_object_id.clone().expect("object");
    assert_missing(accounts[0].provider.as_ref(), &object);
}

#[test]
fn a_not_found_delete_counts_as_success_and_rolls_back_the_journal() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let account = common::authorize(&factory);
    let id = "00000000-0000-0000-0000-000000000001";
    factory
        .arm_failure(&account.credentials, "delete_object", "provider.delete.not_found", None)
        .expect("arm delete");
    let accounts = [account];
    let providers = providers_for(&accounts, &[id]);
    let mut source = ChunkedSource::new(b"abcdef", 8);
    let run = run_rollback(
        &providers,
        vec![known(id, 100)],
        &mut source,
        6,
        &CancelFlag::new(),
        RecordingCommit::failing(),
    );
    assert!(matches!(run.result, Err(Error::CommitFailed)));
    assert!(run.cleanup.delays().is_empty());
    let saved = last_upload_record(&run.journal);
    assert_eq!(saved.state, storage::UploadState::RolledBack);
    assert!(run.reservations.rows().is_empty());
}

#[test]
fn a_persistent_delete_failure_keeps_the_journal_and_reservations() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let account = common::authorize(&factory);
    let id = "00000000-0000-0000-0000-000000000001";
    factory
        .arm_failure(&account.credentials, "delete_object", "provider.auth.expired", None)
        .expect("arm delete");
    let accounts = [account];
    let providers = providers_for(&accounts, &[id]);
    let mut source = ChunkedSource::new(b"abcdef", 8);
    let run = run_rollback(
        &providers,
        vec![known(id, 100)],
        &mut source,
        6,
        &CancelFlag::new(),
        RecordingCommit::failing(),
    );
    assert!(matches!(run.result, Err(Error::CommitFailed)));
    let saved = last_upload_record(&run.journal);
    assert_ne!(saved.state, storage::UploadState::RolledBack);
    assert!(!run.reservations.rows().is_empty());
    let object = saved.parts[0].provider_object_id.clone().expect("object");
    assert!(block_on(accounts[0].provider.stat(&object)).is_ok());
}

#[test]
fn a_cancelled_operation_does_not_stop_cleanup_retries() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let account = common::authorize(&factory);
    let id = "00000000-0000-0000-0000-000000000001";
    factory
        .arm_failure(&account.credentials, "delete_object", "provider.transient", None)
        .expect("arm delete");
    let accounts = [account];
    let providers = providers_for(&accounts, &[id]);
    let cancel = CancelFlag::new();
    let mut source = FailingSource::cancelling(b"abcdef", 6, cancel.clone());
    let run = run_rollback(
        &providers,
        vec![known(id, 100)],
        &mut source,
        6,
        &cancel,
        RecordingCommit::new(),
    );
    assert!(cancel.is_cancelled());
    assert!(matches!(run.result, Err(Error::SourceFailed)));
    assert!(!run.cleanup.delays().is_empty());
    let saved = last_upload_record(&run.journal);
    assert_eq!(saved.state, storage::UploadState::RolledBack);
    let object = saved.parts[0].provider_object_id.clone().expect("object");
    assert_missing(accounts[0].provider.as_ref(), &object);
}

fn two_account_fixture() -> (provider_local::MockFactory, Vec<common::Authorized>, [&'static str; 2])
{
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let accounts = vec![common::authorize(&factory), common::authorize(&factory)];
    let ids = ["00000000-0000-0000-0000-000000000001", "00000000-0000-0000-0000-000000000002"];
    (factory, accounts, ids)
}

#[test]
fn rollback_aborts_the_in_flight_upload_session() {
    let (_factory, accounts, ids) = two_account_fixture();
    let providers = providers_for(&accounts, &ids);
    let spaces = ids.iter().map(|id| known(id, 10)).collect();
    let plaintext: Vec<u8> = (0..20u8).collect();
    let mut source = FailingSource::new(&plaintext, 15);
    let run = run_rollback(
        &providers,
        spaces,
        &mut source,
        20,
        &CancelFlag::new(),
        RecordingCommit::new(),
    );
    assert!(matches!(run.result, Err(Error::SourceFailed)));
    let saved = last_upload_record(&run.journal);
    assert_eq!(saved.state, storage::UploadState::RolledBack);
    let (account, token) = unfinished_session(&saved);
    let provider = providers.get(&account).expect("provider");
    let error = block_on(provider.resume_upload(&token)).err().expect("session aborted");
    assert_eq!(error.code(), "provider.upload.session_missing");
}

#[test]
fn a_failed_session_abort_does_not_block_rollback() {
    let (factory, accounts, ids) = two_account_fixture();
    for account in &accounts {
        factory
            .arm_failure(&account.credentials, "resume_upload", "provider.transient", None)
            .expect("arm resume");
    }
    let providers = providers_for(&accounts, &ids);
    let spaces = ids.iter().map(|id| known(id, 10)).collect();
    let plaintext: Vec<u8> = (0..20u8).collect();
    let mut source = FailingSource::new(&plaintext, 15);
    let run = run_rollback(
        &providers,
        spaces,
        &mut source,
        20,
        &CancelFlag::new(),
        RecordingCommit::new(),
    );
    assert!(matches!(run.result, Err(Error::SourceFailed)));
    let saved = last_upload_record(&run.journal);
    assert_eq!(saved.state, storage::UploadState::RolledBack);
    assert!(run.reservations.rows().is_empty());
    let completed =
        saved.parts.iter().find(|part| part.provider_object_id.is_some()).expect("completed part");
    let provider = providers.get(&completed.plan.account_id).expect("provider");
    assert_missing(provider, completed.provider_object_id.as_ref().expect("object"));
}

#[test]
fn rollback_aborts_the_session_even_when_part_deletion_fails() {
    let (factory, accounts, ids) = two_account_fixture();
    for account in &accounts {
        factory
            .arm_failure(&account.credentials, "delete_object", "provider.auth.expired", None)
            .expect("arm delete");
    }
    let providers = providers_for(&accounts, &ids);
    let spaces = ids.iter().map(|id| known(id, 10)).collect();
    let plaintext: Vec<u8> = (0..20u8).collect();
    let mut source = FailingSource::new(&plaintext, 15);
    let run = run_rollback(
        &providers,
        spaces,
        &mut source,
        20,
        &CancelFlag::new(),
        RecordingCommit::new(),
    );
    assert!(matches!(run.result, Err(Error::SourceFailed)));
    let saved = last_upload_record(&run.journal);
    assert_ne!(saved.state, storage::UploadState::RolledBack);
    assert!(!run.reservations.rows().is_empty());
    let (account, token) = unfinished_session(&saved);
    let provider = providers.get(&account).expect("provider");
    let error = block_on(provider.resume_upload(&token)).err().expect("session aborted");
    assert_eq!(error.code(), "provider.upload.session_missing");
    let completed =
        saved.parts.iter().find(|part| part.provider_object_id.is_some()).expect("completed part");
    let completed_provider = providers.get(&completed.plan.account_id).expect("provider");
    assert!(block_on(
        completed_provider.stat(completed.provider_object_id.as_ref().expect("object"))
    )
    .is_ok());
}

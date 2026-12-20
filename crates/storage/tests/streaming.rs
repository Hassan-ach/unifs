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

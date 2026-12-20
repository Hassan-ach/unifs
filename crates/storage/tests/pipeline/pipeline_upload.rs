use super::*;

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
        let expected = storage::md5_hash(&plaintext[start..end]);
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
            cancel: &CancelFlag::new(),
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
            cancel: &CancelFlag::new(),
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
            cancel: &CancelFlag::new(),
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

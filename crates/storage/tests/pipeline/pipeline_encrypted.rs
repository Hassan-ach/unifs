use super::*;

#[test]
fn encrypted_upload_and_range_download_authenticate_covering_segments() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let account = common::authorize(&factory);
    let id = account_id("00000000-0000-0000-0000-000000000001");
    let providers = providers(vec![(account.provider.as_ref(), id)]);
    let file = file_id("10000000-0000-0000-0000-000000000001");
    let key = crypto::SecretKey::from_bytes([9u8; 32]);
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
    let key = crypto::SecretKey::from_bytes([9u8; 32]);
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
fn a_ranged_download_uses_the_header_segment_size_over_the_profile() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let account = common::authorize(&factory);
    let id = account_id("00000000-0000-0000-0000-000000000001");
    let providers = providers(vec![(account.provider.as_ref(), id)]);
    let file = file_id("10000000-0000-0000-0000-000000000001");
    let key = crypto::SecretKey::from_bytes([9u8; 32]);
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
    let parts = part_records(file, &uploaded.outcome.parts);
    let journal = MemoryJournal::new();
    let clock = TestClock::new(1_700_000_006_000);
    let mut rng = TestRng::new(17);
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let progress = RecordingProgress::new();
    let flags = RecordingFlags::new();
    let retry = RecordingRetry::new();
    let mut stale_profile = encrypted_profile(file, 40);
    stale_profile.segment_size = 8;
    let ranged = block_on(download(
        DownloadRequest {
            operation_id: OperationId::from_bytes([9u8; 16]),
            file_id: file,
            profile: stale_profile,
            key: Some(&key),
            parts: &parts,
            range: Some(ByteRange { start: 9, max_len: 5 }),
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
    .expect("range");
    assert_eq!(ranged.plaintext, &plaintext[9..14]);
}

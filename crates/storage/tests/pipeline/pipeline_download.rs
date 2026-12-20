use super::*;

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
    assert_eq!(outcome.flagged, Some(FlagReason::AppHashMismatch));
}

#[test]
fn download_flags_a_missing_object_before_streaming() {
    let factory = factory(1, QuotaState::Finite { total_bytes: 10_000_000, used_bytes: 0 });
    let account = common::authorize(&factory);
    let id = account_id("00000000-0000-0000-0000-000000000001");
    let providers = providers(vec![(account.provider.as_ref(), id)]);
    let file = file_id("10000000-0000-0000-0000-000000000002");
    let uploaded = run_upload(
        &providers,
        file,
        OperationId::from_bytes([2u8; 16]),
        plain_profile(file, 11),
        None,
        b"hello world",
        vec![known("00000000-0000-0000-0000-000000000001", 100)],
        4,
        RecordingCommit::new(),
    )
    .expect("upload");
    let mut parts = part_records(file, &uploaded.outcome.parts);
    parts[0].provider_object_id =
        ProviderObjectId::new("missing-object".to_owned()).expect("object id");
    let journal = MemoryJournal::new();
    let clock = TestClock::new(1_700_000_003_000);
    let mut rng = TestRng::new(15);
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let progress = RecordingProgress::new();
    let flags = RecordingFlags::new();
    let retry = RecordingRetry::new();
    let outcome = block_on(download(
        DownloadRequest {
            operation_id: OperationId::from_bytes([6u8; 16]),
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
    assert_eq!(outcome.flagged, Some(FlagReason::ObjectMissing));
    assert_eq!(flags.flags.lock().expect("flags").clone(), vec![(file, FlagReason::ObjectMissing)]);
}

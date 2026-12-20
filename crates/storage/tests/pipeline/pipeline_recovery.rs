use super::*;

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
            cancel: &CancelFlag::new(),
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
            cancel: &CancelFlag::new(),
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
fn finish_upload_resumes_from_a_vault_committed_journal() {
    let file = file_id("10000000-0000-0000-0000-000000000001");
    let account = account_id("00000000-0000-0000-0000-000000000001");
    let operation = OperationId::from_bytes([14u8; 16]);
    let plan = PlacementPlan {
        stored_size: 6,
        parts: vec![PartPlan {
            part_index: PartIndex(0),
            byte_offset: 0,
            byte_length: 6,
            account_id: account,
        }],
    };
    let store = MemoryJournal::new();
    let reservations = MemoryReservations::new();
    let mut journal = UploadJournal::start(operation, file, &plan, timestamp(0));
    journal.state = UploadState::VaultCommitted;
    store.save(&JournalRecord::Upload(journal.clone())).expect("save");
    storage::reserve_plan(&reservations, &operation, &plan).expect("reserve");
    storage::finish_upload(&mut journal, &store, &reservations, timestamp(10)).expect("finish");
    assert_eq!(journal.state, UploadState::Complete);
    assert!(reservations.rows().is_empty());
    match store.records().first().expect("journal") {
        JournalRecord::Upload(saved) => assert_eq!(saved.state, UploadState::Complete),
        other => panic!("unexpected record: {other:?}"),
    }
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
    let empty = storage::Providers::new(Vec::new());
    let outcome = block_on(resume_delete(
        operation,
        policy(),
        &CancelFlag::new(),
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
    storage::finish_delete(&mut journal, &store, clock.now().expect("clock"))
        .expect("finish delete");
    match store.records().first().expect("journal") {
        JournalRecord::Delete(journal) => {
            assert_eq!(journal.state, storage::DeleteState::Done)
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
        &cancel,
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

#[test]
fn a_pre_cancelled_delete_keeps_the_parts_and_the_journal_untouched() {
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
    let clock = TestClock::new(1_700_000_010_000);
    let mut rng = TestRng::new(21);
    let commit = RecordingCommit::new();
    let progress = RecordingProgress::new();
    let retry = RecordingRetry::new();
    let cancel = CancelFlag::new();
    cancel.set();
    let result = block_on(delete_objects(
        DeleteRequest {
            operation_id: OperationId::from_bytes([13u8; 16]),
            file_id: file,
            parts,
            retry_policy: policy(),
            cancel: &cancel,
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
    ));
    assert_eq!(result.expect_err("cancelled"), Error::Cancelled);
    assert!(journal.records().is_empty());
    assert!(commit.changes().is_empty());
    let info = block_on(account.provider.stat(&object)).expect("part survives");
    assert_eq!(info.size, 11);
}

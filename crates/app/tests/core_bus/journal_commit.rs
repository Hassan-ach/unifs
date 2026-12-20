use super::*;

#[tokio::test]
async fn a_multi_file_upload_replans_with_fresh_quota_per_file() {
    let harness = common::build_harness();
    let first = harness.submit_and_wait(connect_command()).await;
    let master = match common::completed(&first) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let second = harness.submit_and_wait(connect_command()).await;
    let backup = match common::completed(&second) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let master_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, master)).unwrap().unwrap();
    let backup_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, backup)).unwrap().unwrap();
    harness
        .factory
        .set_quota(
            master_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 1_000_000, used_bytes: 0 },
        )
        .unwrap();
    harness
        .factory
        .set_quota(
            backup_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 100, used_bytes: 0 },
        )
        .unwrap();
    let first_bytes = vec![b'a'; 60];
    let second_bytes = vec![b'b'; 60];
    harness.files.put("/in/a.txt", &first_bytes);
    harness.files.put("/in/b.txt", &second_bytes);
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/a.txt"), PathBuf::from("/in/b.txt")],
            encryption: None,
        })
        .await;
    match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => assert_eq!(files.len(), 2),
        other => panic!("unexpected result {other:?}"),
    }
}
#[tokio::test]
async fn a_failed_compaction_verification_keeps_the_change_records() {
    let harness = common::build_harness_with_config(common::eager_compaction_config());
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.submit_and_wait(unlock_command(common::PASSWORD)).await;
    let credentials = master_credentials(&harness, vault_id).await;
    harness
        .factory
        .arm_failure(credentials.as_bytes(), "stat", "provider.transient", None)
        .expect("arm the snapshot verification");
    let events = harness
        .submit_and_wait(Command::CreateFolder { parent_id: root_id(), name: "Docs".to_owned() })
        .await;
    assert!(matches!(common::completed(&events), CommandResult::FolderCreated { .. }));
    assert!(
        vault_change_record_count(&harness, vault_id).await >= 1,
        "a failed snapshot verification must not delete the change records"
    );
}
#[tokio::test]
async fn rotation_resume_keeps_the_dual_envelope_key() {
    let harness = common::build_harness_quiet();
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.submit_and_wait(unlock_command(common::PASSWORD)).await;
    let credentials = master_credentials(&harness, vault_id).await;
    harness
        .factory
        .arm_failure_after(credentials.as_bytes(), "begin_upload", "provider.transient", None, 2)
        .expect("arm the snapshot upload");
    let failed = harness
        .submit_and_wait(Command::RotateVaultKey { password: SecretString::new(common::PASSWORD) })
        .await;
    assert!(matches!(common::terminal(&failed), protocol::RequestEvent::Failed(_)));
    harness
        .factory
        .arm_failure(credentials.as_bytes(), "revoke", "provider.transient", None)
        .expect("disarm the staged failure");

    let resumed = harness
        .app
        .resume_rotation(&SecretString::new(common::PASSWORD))
        .await
        .expect("rotation resume");
    match resumed {
        CommandResult::VaultKeyRotated { key_version, .. } => assert_eq!(key_version.0, 2),
        other => panic!("unexpected result {other:?}"),
    }
    assert_eq!(newest_envelope_versions(&harness, vault_id).await, vec![2]);
}
#[tokio::test]
async fn rotation_resume_after_the_finished_marker_does_not_start_a_new_rotation() {
    let harness = common::build_harness_quiet();
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.submit_and_wait(unlock_command(common::PASSWORD)).await;
    let credentials = master_credentials(&harness, vault_id).await;
    harness
        .factory
        .arm_failure_after(credentials.as_bytes(), "begin_upload", "provider.transient", None, 5)
        .expect("arm the first recovery copy upload");
    let failed = harness
        .submit_and_wait(Command::RotateVaultKey { password: SecretString::new(common::PASSWORD) })
        .await;
    assert!(matches!(common::terminal(&failed), protocol::RequestEvent::Failed(_)));
    harness
        .factory
        .arm_failure(credentials.as_bytes(), "revoke", "provider.transient", None)
        .expect("disarm the staged failure");

    let resumed = harness
        .app
        .resume_rotation(&SecretString::new(common::PASSWORD))
        .await
        .expect("rotation resume");
    match resumed {
        CommandResult::VaultKeyRotated { key_version, .. } => assert_eq!(key_version.0, 2),
        other => panic!("unexpected result {other:?}"),
    }
    assert_eq!(newest_envelope_versions(&harness, vault_id).await, vec![2]);
}
#[tokio::test]
async fn a_mutating_request_id_is_refused_after_a_restart() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let request_id = harness.request_id();
    let first = harness
        .submit_and_wait_with_id(
            request_id,
            Command::CreateFolder { parent_id: root_id(), name: "Once".to_owned() },
        )
        .await;
    assert!(matches!(common::completed(&first), CommandResult::FolderCreated { .. }));
    let restarted = harness.restart(path.clone(), 0);
    drop(harness);
    let replay = restarted
        .submit_and_wait_with_id(
            request_id,
            Command::CreateFolder { parent_id: root_id(), name: "Once".to_owned() },
        )
        .await;
    assert_eq!(common::failed(&replay).code.as_str(), "app.operation.finished");
}
#[tokio::test]
async fn a_failed_rollback_cleanup_keeps_the_journal_pending() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.files.put("/in/source.txt", b"a durable upload source");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/source.txt")],
            encryption: None,
        })
        .await;
    let file = match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    let restarted = harness.restart(path.clone(), 1);
    drop(harness);
    let interrupted_file = NodeId::from_uuid(Uuid::new_v4());
    let operation = storage::OperationId::from_bytes([32u8; 16]);
    let request_id = RequestId::from_uuid(Uuid::from_bytes(*operation.as_bytes()));
    let now = Timestamp { unix_ms: common::START_MS + 11 };
    let account_id = {
        let mut database = db::Database::open(&path).unwrap();
        let parts = database.parts(file).unwrap();
        let part = parts[0].clone();
        let plan = storage::PlacementPlan {
            stored_size: part.byte_length,
            parts: vec![storage::PartPlan {
                part_index: part.part_index,
                byte_offset: part.byte_offset,
                byte_length: part.byte_length,
                account_id: part.account_id,
            }],
        };
        let mut journal = storage::UploadJournal::start(operation, interrupted_file, &plan, now);
        journal.state = storage::UploadState::Uploading;
        journal.parts[0].provider_object_id =
            Some(types::ProviderObjectId::parse_bytes(b"orphan-part").unwrap());
        journal.parts[0].confirmed_offset = part.byte_length;
        journal.parts[0].provider_hash = part.provider_hash.clone();
        journal.parts[0].app_hash = part.app_hash.clone();
        journal.parts[0].provider_modified_at = Some(part.provider_modified_at.clone());
        journal.parts[0].status = types::PartStatus::Verified;
        let record = storage::JournalRecord::Upload(journal);
        let payload = app::encode_storage_journal(&record).unwrap();
        database.append_journal(request_id, db::JournalKind::Upload, &payload, now).unwrap();
        database.reserve(request_id, part.account_id, part.byte_length).unwrap();
        part.account_id
    };
    let credentials = restarted
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, account_id))
        .unwrap()
        .unwrap();
    restarted
        .factory
        .arm_failure(credentials.as_bytes(), "delete_object", "provider.auth.expired", None)
        .unwrap();
    let unlocked = restarted.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    let report = restarted.app.recover_interrupted().await.unwrap();
    assert_eq!(report.errors, 1);
    let database = db::Database::open(&path).unwrap();
    let entry = database.journal_entry(request_id).unwrap().unwrap();
    assert_eq!(entry.state, db::JournalState::Pending);
}
#[tokio::test]
async fn an_undecodable_journal_entry_fails_and_releases_its_reservation() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    harness.files.put("/in/source.txt", b"a durable upload source");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/source.txt")],
            encryption: None,
        })
        .await;
    let file = match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    let restarted = harness.restart(path.clone(), 0);
    drop(harness);
    let request_id = RequestId::from_uuid(Uuid::new_v4());
    let now = Timestamp { unix_ms: common::START_MS + 12 };
    {
        let mut database = db::Database::open(&path).unwrap();
        let part = database.parts(file).unwrap()[0].clone();
        database
            .append_journal(request_id, db::JournalKind::Upload, b"not a journal", now)
            .unwrap();
        database.reserve(request_id, part.account_id, 10).unwrap();
    }
    let unlocked = restarted.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    restarted.app.recover_interrupted().await.unwrap();
    let database = db::Database::open(&path).unwrap();
    assert_eq!(
        database.journal_entry(request_id).unwrap().unwrap().state,
        db::JournalState::Failed
    );
    assert!(database
        .reservations()
        .unwrap()
        .iter()
        .all(|reservation| reservation.transaction_id != request_id));
}
#[tokio::test]
async fn an_undecodable_applied_journal_is_reported_as_an_error() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let request_id = RequestId::from_uuid(Uuid::new_v4());
    let now = Timestamp { unix_ms: common::START_MS + 13 };
    {
        let mut database = db::Database::open(&path).unwrap();
        database
            .append_journal(request_id, db::JournalKind::Upload, b"not a journal", now)
            .unwrap();
        database.mark_journal_applied(request_id, now).unwrap();
    }
    let restarted = harness.restart(path.clone(), 0);
    drop(harness);
    let report = restarted.app.recover_interrupted().await.unwrap();
    assert_eq!(report.errors, 1);
    let database = db::Database::open(&path).unwrap();
    assert_eq!(
        database.journal_entry(request_id).unwrap().unwrap().state,
        db::JournalState::Applied
    );
}
#[tokio::test]
async fn a_commit_in_flight_without_its_record_rolls_back() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.files.put("/in/source.txt", b"a durable upload source");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/source.txt")],
            encryption: None,
        })
        .await;
    let file = match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    let part = db::Database::open(&path).unwrap().parts(file).unwrap()[0].clone();
    let restarted = harness.restart(path.clone(), 1);
    drop(harness);
    let operation = storage::OperationId::from_bytes([41u8; 16]);
    let request_id = RequestId::from_uuid(Uuid::from_bytes(*operation.as_bytes()));
    let now = Timestamp { unix_ms: common::START_MS + 21 };
    inject_upload_journal(
        &path,
        operation,
        request_id,
        NodeId::from_uuid(Uuid::new_v4()),
        &part,
        storage::UploadState::VaultCommitInFlight,
        Some("change-00000000000000000099-deadbeef"),
        now,
        true,
    );
    let unlocked = restarted.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    let report = restarted.app.recover_interrupted().await.unwrap();
    assert_eq!(report.uploads_rolled_back, 1);
    let database = db::Database::open(&path).unwrap();
    assert_eq!(
        database.journal_entry(request_id).unwrap().unwrap().state,
        db::JournalState::Applied
    );
    drop(database);
    let credentials = restarted
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, part.account_id))
        .unwrap()
        .unwrap();
    let provider = restarted.factory.restore(credentials.as_bytes()).unwrap();
    provider
        .stat(&part.provider_object_id)
        .await
        .expect("a committed part must survive the resolved rollback");
}
#[tokio::test]
async fn an_absent_upload_commit_keeps_the_parts_for_orphan_collection() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at_quiet(path.clone());
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let credentials = master_credentials(&harness, vault_id).await;
    harness.files.put("/in/source.txt", b"abc");
    harness
        .factory
        .arm_failure_after(
            credentials.as_bytes(),
            "begin_upload",
            "provider.object_name.invalid",
            None,
            2,
        )
        .expect("arm the upload commit");
    let request_id = harness.request_id();
    let upload = harness
        .submit_and_wait_with_id(
            request_id,
            Command::UploadFiles {
                parent_id: root_id(),
                paths: vec![PathBuf::from("/in/source.txt")],
                encryption: None,
            },
        )
        .await;
    assert_eq!(common::failed(&upload).code.as_str(), "provider.object_name.invalid");
    let database = db::Database::open(&path).unwrap();
    let entry = database
        .journal_entries(None)
        .unwrap()
        .into_iter()
        .find(|entry| entry.kind == db::JournalKind::Upload)
        .expect("the upload journal");
    assert_eq!(entry.state, db::JournalState::Applied);
    let transaction = entry.operation_id;
    assert!(database
        .reservations()
        .unwrap()
        .iter()
        .all(|reservation| reservation.transaction_id != transaction));
    drop(database);
    harness
        .factory
        .arm_failure(credentials.as_bytes(), "revoke", "provider.transient", None)
        .expect("disarm the staged failure");
    harness.app.recover_interrupted().await.unwrap();
    let database = db::Database::open(&path).unwrap();
    assert!(
        database.children_of(root_id()).unwrap().is_empty(),
        "the pending upload node must be removed once the commit is absent"
    );
    drop(database);
    let provider = harness.factory.restore(credentials.as_bytes()).unwrap();
    let data = provider.ensure_location(LocationKind::Data).await.unwrap();
    let mut kept = 0;
    let mut token = None;
    loop {
        let page = provider
            .list_page(
                &data,
                &PageRequest { page_size: 1000, page_token: token.clone() },
                &CancelFlag::new(),
            )
            .await
            .unwrap();
        kept += page.items.len();
        token = page.next_token;
        if token.is_none() {
            break;
        }
    }
    assert_eq!(kept, 1, "the uploaded part must stay for the orphan scan");
}

#[tokio::test]
async fn a_commit_in_flight_with_its_record_rolls_forward() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.files.put("/in/source.txt", b"a durable upload source");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/source.txt")],
            encryption: None,
        })
        .await;
    let file = match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    let part = db::Database::open(&path).unwrap().parts(file).unwrap()[0].clone();
    let credentials = harness
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, part.account_id))
        .unwrap()
        .unwrap();
    let provider = harness.factory.restore(credentials.as_bytes()).unwrap();
    let vault = provider.ensure_location(LocationKind::Vault).await.unwrap();
    let objects = {
        let mut items = Vec::new();
        let mut token = None;
        loop {
            let page = provider
                .list_page(
                    &vault,
                    &PageRequest { page_size: 1000, page_token: token.clone() },
                    &CancelFlag::new(),
                )
                .await
                .unwrap();
            items.extend(page.items);
            token = page.next_token;
            if token.is_none() {
                break;
            }
        }
        items
    };
    let record_name = objects
        .iter()
        .filter_map(|object| std::str::from_utf8(&object.name).ok())
        .find(|name| name.starts_with("change-00000000000000000002-"))
        .expect("the upload commit record")
        .to_owned();
    let restarted = harness.restart(path.clone(), 1);
    drop(harness);
    let operation = storage::OperationId::from_bytes([42u8; 16]);
    let request_id = RequestId::from_uuid(Uuid::from_bytes(*operation.as_bytes()));
    let now = Timestamp { unix_ms: common::START_MS + 22 };
    inject_upload_journal(
        &path,
        operation,
        request_id,
        file,
        &part,
        storage::UploadState::VaultCommitInFlight,
        Some(&record_name),
        now,
        true,
    );
    let unlocked = restarted.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    let report = restarted.app.recover_interrupted().await.unwrap();
    assert_eq!(report.uploads_rolled_back, 0);
    let database = db::Database::open(&path).unwrap();
    assert!(
        database.journal_entry(request_id).unwrap().is_none(),
        "a completed upload journal is removed"
    );
}
#[tokio::test]
async fn rotation_resumes_from_a_persisted_key_journal_after_restart() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let request_id = RequestId::from_uuid(Uuid::new_v4());
    let payload = app::encode_key_journal_payload("started", &[]).unwrap();
    let now = Timestamp { unix_ms: common::START_MS + 20 };
    {
        let mut database = db::Database::open(&path).unwrap();
        database
            .append_journal(request_id, db::JournalKind::VaultKeyRotation, &payload, now)
            .unwrap();
    }
    let restarted = harness.restart(path.clone(), 0);
    drop(harness);
    let unlocked = restarted.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    let result = restarted.app.resume_rotation(&SecretString::new(common::PASSWORD)).await.unwrap();
    match result {
        CommandResult::VaultKeyRotated { key_version, recovery_keys, .. } => {
            assert_eq!(key_version.0, 2);
            assert!(recovery_keys.is_some());
        }
        other => panic!("unexpected result {other:?}"),
    }
    match restarted.query(Query::GetRecoveryStatus).await {
        QueryReply::Ok(QueryResult::RecoveryStatus(status)) => {
            assert_eq!(status.copies_present, 5);
        }
        other => panic!("unexpected reply {other:?}"),
    }
    let database = db::Database::open(&path).unwrap();
    let entry = database.journal_entry(request_id).unwrap().unwrap();
    assert_eq!(entry.state, db::JournalState::Applied);
}

async fn harness_with_pending_upload(
    path: &std::path::Path,
) -> (common::Harness, NodeId, types::PartRecord) {
    let harness = common::build_harness_at_quiet(path.to_path_buf());
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.files.put("/in/complete.txt", b"a durable upload source");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/complete.txt")],
            encryption: None,
        })
        .await;
    let file = match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    let part = db::Database::open(path).unwrap().parts(file).unwrap()[0].clone();
    let credentials = master_credentials(&harness, vault_id).await;
    harness.files.put("/in/source.txt", b"abc");
    harness
        .factory
        .arm_failure_after(
            credentials.as_bytes(),
            "begin_upload",
            "provider.object_name.invalid",
            None,
            2,
        )
        .expect("arm the upload commit");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/source.txt")],
            encryption: None,
        })
        .await;
    assert_eq!(common::failed(&upload).code.as_str(), "provider.object_name.invalid");
    harness
        .factory
        .arm_failure(credentials.as_bytes(), "revoke", "provider.transient", None)
        .expect("disarm the staged failure");
    let pending = db::Database::open(path)
        .unwrap()
        .children_of(root_id())
        .unwrap()
        .into_iter()
        .find(|row| row.record.status == NodeStatus::Pending)
        .expect("the pending upload node")
        .record
        .node_id;
    (harness, pending, part)
}

fn remove_upload_journals(path: &std::path::Path) {
    let mut database = db::Database::open(path).unwrap();
    for entry in database.journal_entries(Some(db::JournalKind::Upload)).unwrap() {
        database.remove_journal_entry(entry.operation_id).unwrap();
    }
}

#[tokio::test]
async fn an_incomplete_applied_upload_journal_is_reported_as_an_error() {
    let path = common::temp_database_path();
    let (harness, pending, part) = harness_with_pending_upload(&path).await;
    remove_upload_journals(&path);
    let operation = storage::OperationId::from_bytes([61u8; 16]);
    let request_id = RequestId::from_uuid(Uuid::from_bytes(*operation.as_bytes()));
    let now = Timestamp { unix_ms: common::START_MS + 40 };
    inject_upload_journal(
        &path,
        operation,
        request_id,
        pending,
        &part,
        storage::UploadState::VaultCommitted,
        None,
        now,
        false,
    );
    {
        let mut database = db::Database::open(&path).unwrap();
        database.mark_journal_applied(request_id, now).unwrap();
    }
    let report = harness.app.recover_interrupted().await.unwrap();
    assert_eq!(report.errors, 1);
    let database = db::Database::open(&path).unwrap();
    assert_eq!(database.node(pending).unwrap().unwrap().record.status, NodeStatus::Pending);
    assert_eq!(
        database.journal_entry(request_id).unwrap().unwrap().state,
        db::JournalState::Applied
    );
}

async fn rotation_harness(path: PathBuf) -> (common::Harness, types::VaultId) {
    let harness = common::build_harness_at_quiet(path);
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.submit_and_wait(unlock_command(common::PASSWORD)).await;
    (harness, vault_id)
}

async fn arm_failed_rotation(harness: &common::Harness, vault_id: types::VaultId) {
    let credentials = master_credentials(harness, vault_id).await;
    harness
        .factory
        .arm_failure_after(credentials.as_bytes(), "begin_upload", "provider.transient", None, 2)
        .expect("arm the snapshot upload");
    let failed = harness
        .submit_and_wait(Command::RotateVaultKey { password: SecretString::new(common::PASSWORD) })
        .await;
    assert!(matches!(common::terminal(&failed), protocol::RequestEvent::Failed(_)));
    harness
        .factory
        .arm_failure(credentials.as_bytes(), "revoke", "provider.transient", None)
        .expect("disarm the staged failure");
}

#[tokio::test]
async fn a_retried_rotation_resumes_the_pending_journal() {
    let (harness, vault_id) = rotation_harness(common::temp_database_path()).await;
    arm_failed_rotation(&harness, vault_id).await;

    let retried = harness
        .submit_and_wait(Command::RotateVaultKey { password: SecretString::new(common::PASSWORD) })
        .await;
    match common::completed(&retried) {
        CommandResult::VaultKeyRotated { key_version, .. } => assert_eq!(key_version.0, 2),
        other => panic!("unexpected result {other:?}"),
    }
    assert_eq!(newest_envelope_versions(&harness, vault_id).await, vec![2]);
}

#[tokio::test]
async fn a_retried_rotation_repairs_an_open_rotation_without_a_journal() {
    let path = common::temp_database_path();
    let (harness, vault_id) = rotation_harness(path.clone()).await;
    arm_failed_rotation(&harness, vault_id).await;
    let mut database = db::Database::open(&path).unwrap();
    for entry in database.journal_entries(Some(db::JournalKind::VaultKeyRotation)).unwrap() {
        database.remove_journal_entry(entry.operation_id).unwrap();
    }
    drop(database);

    let retried = harness
        .submit_and_wait(Command::RotateVaultKey { password: SecretString::new(common::PASSWORD) })
        .await;
    match common::completed(&retried) {
        CommandResult::VaultKeyRotated { key_version, .. } => assert_eq!(key_version.0, 3),
        other => panic!("unexpected result {other:?}"),
    }
    assert_eq!(newest_envelope_versions(&harness, vault_id).await, vec![3]);
}

#[tokio::test]
async fn a_failing_journal_does_not_stop_a_later_journal() {
    let path = common::temp_database_path();
    let (harness, pending, part) = harness_with_pending_upload(&path).await;
    remove_upload_journals(&path);
    let failing = storage::OperationId::from_bytes([62u8; 16]);
    let failing_id = RequestId::from_uuid(Uuid::from_bytes(*failing.as_bytes()));
    let failing_now = Timestamp { unix_ms: common::START_MS + 41 };
    inject_upload_journal(
        &path,
        failing,
        failing_id,
        pending,
        &part,
        storage::UploadState::VaultCommitted,
        None,
        failing_now,
        false,
    );
    let recoverable = storage::OperationId::from_bytes([63u8; 16]);
    let recoverable_id = RequestId::from_uuid(Uuid::from_bytes(*recoverable.as_bytes()));
    let recoverable_now = Timestamp { unix_ms: common::START_MS + 42 };
    inject_upload_journal(
        &path,
        recoverable,
        recoverable_id,
        pending,
        &part,
        storage::UploadState::VaultCommitted,
        None,
        recoverable_now,
        true,
    );
    {
        let mut database = db::Database::open(&path).unwrap();
        database.mark_journal_applied(failing_id, failing_now).unwrap();
        database.mark_journal_applied(recoverable_id, recoverable_now).unwrap();
    }
    let report = harness.app.recover_interrupted().await.unwrap();
    assert_eq!(report.errors, 1);
    let database = db::Database::open(&path).unwrap();
    assert_eq!(database.node(pending).unwrap().unwrap().record.status, NodeStatus::Complete);
    assert!(
        database.journal_entry(recoverable_id).unwrap().is_none(),
        "an applied vault-committed upload is finalized once its node is complete"
    );
}

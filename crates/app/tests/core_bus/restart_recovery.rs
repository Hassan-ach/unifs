use super::*;

#[tokio::test]
async fn disconnect_and_reconnect_preserve_vault_records() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let second = harness.submit_and_wait(connect_command()).await;
    let account_id = match common::completed(&second) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let events = harness.submit_and_wait(Command::DisconnectAccount { account_id }).await;
    assert!(matches!(common::completed(&events), CommandResult::AccountDisconnected { .. }));
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let account =
        accounts.iter().find(|account| account.account_id == account_id).expect("account");
    assert_eq!(account.status, types::AccountStatus::Disconnected);
    let events = harness.submit_and_wait(reconnect_command(account_id)).await;
    match common::completed(&events) {
        CommandResult::AccountConnected { account } => {
            assert_eq!(account.account_id, account_id);
            assert_eq!(account.status, types::AccountStatus::Active);
        }
        other => panic!("unexpected result {other:?}"),
    }
}
#[tokio::test]
async fn an_unused_secondary_account_can_be_removed() {
    let harness = common::build_harness();
    let first = harness.submit_and_wait(connect_command()).await;
    let master = match common::completed(&first) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let second = harness.submit_and_wait(connect_command()).await;
    let removable = match common::completed(&second) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.submit_and_wait(create_command()).await;
    let events = harness.submit_and_wait(Command::RemoveAccount { account_id: removable }).await;
    assert!(matches!(common::completed(&events), CommandResult::AccountRemoved { .. }));
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].account_id, master);
}
#[test]
fn builder_rejects_incomplete_or_invalid_configuration() {
    let harness = common::build_harness();
    let _ = harness;
    assert_eq!(
        app::UnifsAppBuilder::new().with_bus_capacity(0, 1, 1).build().err().unwrap().code(),
        "app.config.bus"
    );
    assert_eq!(
        app::UnifsAppBuilder::new()
            .with_gdrive(provider_gdrive::GDriveConfig::new("", ""))
            .build()
            .err()
            .unwrap()
            .code(),
        "app.config.gdrive"
    );
}
#[tokio::test]
async fn cancelling_a_queued_operation_stops_it_before_it_runs() {
    let harness = ready_harness().await;
    harness.files.put("/in/large.bin", &vec![7u8; 100_000]);
    harness.files.put("/in/queued.bin", b"queued");
    let first = harness.submit(Command::UploadFiles {
        parent_id: root_id(),
        paths: vec![PathBuf::from("/in/large.bin")],
        encryption: None,
    });
    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    let queued_id = harness.request_id();
    let second = harness.submit_with_id(
        queued_id,
        Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/queued.bin")],
            encryption: None,
        },
    );
    let cancelled =
        harness.submit_and_wait(Command::CancelOperation { target_request_id: queued_id }).await;
    assert!(matches!(common::completed(&cancelled), CommandResult::OperationCancelled { .. }));
    let first_events = harness.wait(first).await;
    assert!(matches!(common::completed(&first_events), CommandResult::UploadCompleted { .. }));
    let second_events = harness.wait(second).await;
    assert_eq!(common::failed(&second_events).code.as_str(), "app.operation.cancelled");
    let cancelled_state = match harness.query(Query::GetOperations).await {
        QueryReply::Ok(QueryResult::Operations(list)) => list
            .operations
            .into_iter()
            .find(|operation| operation.request_id == queued_id)
            .map(|operation| operation.state),
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(cancelled_state, Some(protocol::OperationState::Cancelled));
}
#[tokio::test]
async fn interrupted_delete_resumes_after_database_restart() {
    let path = common::temp_database_path();
    let config = poll_config(3_600_000, 0);
    let harness = common::build_harness_at_with_config(path.clone(), config);
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.files.put("/in/restart.txt", b"delete me after restart");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/restart.txt")],
            encryption: None,
        })
        .await;
    let file = match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let credentials = harness
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, accounts[0].account_id))
        .unwrap()
        .unwrap();
    harness
        .factory
        .arm_failure(credentials.as_bytes(), "delete_object", "provider.transient", None)
        .unwrap();
    let failed = harness.submit_and_wait(Command::Delete { node_id: file }).await;
    assert_eq!(common::failed(&failed).kind, types::ErrorKind::Transient);
    let restarted = harness.restart_with_config(path.clone(), poll_config(3_600_000, 0));
    drop(harness);
    let unlocked = restarted.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    let report = restarted.app.recover_interrupted().await.unwrap();
    assert_eq!(report.deletes_resumed, 1);
    match restarted.query(Query::ListFolder { parent_id: root_id() }).await {
        QueryReply::Ok(QueryResult::FolderListing(listing)) => assert!(listing.entries.is_empty()),
        other => panic!("unexpected reply {other:?}"),
    }
    drop(restarted);
    let database = db::Database::open(&path).unwrap();
    let journals = database.journal_entries(Some(db::JournalKind::Delete)).unwrap();
    assert!(journals.iter().all(|entry| entry.state == db::JournalState::Applied));
}

fn poll_config(poll_interval_ms: u64, retries: u32) -> support::AppConfig {
    build_config([
        ("sync.poll_interval", ConfigValue::U64(poll_interval_ms)),
        ("transport.max_retries", ConfigValue::U32(retries)),
        ("transport.piece_size", ConfigValue::U32(1)),
        ("placement.headroom", ConfigValue::U64(0)),
        ("argon2.memory_kib", ConfigValue::U32(19_456)),
        ("argon2.iterations", ConfigValue::U32(2)),
        ("argon2.parallelism", ConfigValue::U32(1)),
    ])
    .expect("config")
}

#[tokio::test]
async fn failed_delete_is_retried_by_periodic_maintenance() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at_with_config(path.clone(), poll_config(1_000, 0));
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.files.put("/in/retry.txt", b"retry the delete");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/retry.txt")],
            encryption: None,
        })
        .await;
    let file = match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    let credentials = master_credentials(&harness, vault_id).await;
    harness
        .factory
        .arm_failure(credentials.as_bytes(), "delete_object", "provider.transient", None)
        .expect("arm the delete failure");
    let failed = harness.submit_and_wait(Command::Delete { node_id: file }).await;
    assert_eq!(common::failed(&failed).kind, types::ErrorKind::Transient);
    {
        let database = db::Database::open(&path).unwrap();
        let row = database.node(file).unwrap().expect("a failed delete keeps the node");
        assert_eq!(row.record.status, NodeStatus::Deleting);
    }
    harness
        .factory
        .arm_failure(credentials.as_bytes(), "delete_object", "provider.transient", None)
        .expect("arm the retry failure");
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
    {
        let database = db::Database::open(&path).unwrap();
        let row = database.node(file).unwrap().expect("a failed retry keeps the node");
        assert_eq!(row.record.status, NodeStatus::Deleting);
        let journals = database.journal_entries(Some(db::JournalKind::Delete)).unwrap();
        assert!(journals.iter().any(|entry| entry.state == db::JournalState::Pending));
    }
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let removed = {
            let database = db::Database::open(&path).unwrap();
            database.node(file).unwrap().is_none()
        };
        if removed {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "maintenance must retry the delete");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}
#[tokio::test]
async fn interrupted_upload_journal_rolls_back_after_database_restart() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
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
    let restarted = harness.restart(path.clone(), 0);
    drop(harness);
    let interrupted_file = NodeId::from_uuid(Uuid::new_v4());
    let operation = storage::OperationId::from_bytes([31u8; 16]);
    let request_id = RequestId::from_uuid(Uuid::from_bytes(*operation.as_bytes()));
    let now = Timestamp { unix_ms: common::START_MS + 10 };
    let part_id;
    let part_account;
    {
        let mut database = db::Database::open(&path).unwrap();
        let parts = database.parts(file).unwrap();
        let part = parts[0].clone();
        part_id = part.provider_object_id.clone();
        part_account = part.account_id;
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
        journal.parts[0].provider_object_id = Some(part.provider_object_id.clone());
        journal.parts[0].confirmed_offset = part.byte_length;
        journal.parts[0].provider_hash = part.provider_hash.clone();
        journal.parts[0].app_hash = part.app_hash.clone();
        journal.parts[0].provider_modified_at = Some(part.provider_modified_at.clone());
        journal.parts[0].status = types::PartStatus::Verified;
        let record = storage::JournalRecord::Upload(journal);
        let payload = app::encode_storage_journal(&record).unwrap();
        database.append_journal(request_id, db::JournalKind::Upload, &payload, now).unwrap();
        database.reserve(request_id, part.account_id, part.byte_length).unwrap();
    }
    let unlocked = restarted.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    let report = restarted.app.recover_interrupted().await.unwrap();
    assert_eq!(report.uploads_rolled_back, 1);
    let again = restarted.app.recover_interrupted().await.unwrap();
    assert_eq!(again.uploads_rolled_back, 0);
    let database = db::Database::open(&path).unwrap();
    assert!(database.reservations().unwrap().is_empty());
    let entry = database.journal_entry(request_id).unwrap().unwrap();
    assert_eq!(entry.state, db::JournalState::Applied);
    drop(database);
    let credentials = restarted
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, part_account))
        .unwrap()
        .unwrap();
    let provider = restarted.factory.restore(credentials.as_bytes()).unwrap();
    provider.stat(&part_id).await.expect("a committed part must survive the rollback");
}

fn inject_terminal_upload_journal(
    database: &mut db::Database,
    node_id: NodeId,
    state: storage::UploadState,
    operation: [u8; 16],
    at: Timestamp,
) {
    let operation = storage::OperationId::from_bytes(operation);
    let request_id = RequestId::from_uuid(Uuid::from_bytes(*operation.as_bytes()));
    let plan = storage::PlacementPlan { stored_size: 0, parts: Vec::new() };
    let mut journal = storage::UploadJournal::start(operation, node_id, &plan, at);
    journal.state = state;
    let payload = app::encode_storage_journal(&storage::JournalRecord::Upload(journal)).unwrap();
    database.append_journal(request_id, db::JournalKind::Upload, &payload, at).unwrap();
    database.mark_journal_applied(request_id, at).unwrap();
}

fn inject_applied_rolled_back_upload(
    path: &std::path::Path,
    operation: storage::OperationId,
    file_id: NodeId,
    part: &types::PartRecord,
    at: Timestamp,
) {
    let request_id = RequestId::from_uuid(Uuid::from_bytes(*operation.as_bytes()));
    let plan = storage::PlacementPlan {
        stored_size: part.byte_length,
        parts: vec![storage::PartPlan {
            part_index: part.part_index,
            byte_offset: part.byte_offset,
            byte_length: part.byte_length,
            account_id: part.account_id,
        }],
    };
    let mut journal = storage::UploadJournal::start(operation, file_id, &plan, at);
    journal.state = storage::UploadState::RolledBack;
    journal.parts[0].provider_object_id = Some(part.provider_object_id.clone());
    journal.parts[0].confirmed_offset = part.byte_length;
    let payload = app::encode_storage_journal(&storage::JournalRecord::Upload(journal)).unwrap();
    let mut database = db::Database::open(path).unwrap();
    database.append_journal(request_id, db::JournalKind::Upload, &payload, at).unwrap();
    database.mark_journal_applied(request_id, at).unwrap();
}

async fn harness_with_blocked_rollback(path: &std::path::Path) -> common::Harness {
    let harness = common::build_harness_at_quiet(path.to_path_buf());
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
    harness
}

fn pending_upload_node(path: &std::path::Path) -> NodeId {
    let database = db::Database::open(path).unwrap();
    let pending: Vec<_> = database
        .children_of(root_id())
        .unwrap()
        .into_iter()
        .filter(|row| row.record.status == NodeStatus::Pending)
        .collect();
    assert_eq!(pending.len(), 1, "the pending upload node");
    pending[0].record.node_id
}

#[tokio::test]
async fn restart_recovery_sweeps_a_rolled_back_upload_node() {
    let path = common::temp_database_path();
    let harness = harness_with_blocked_rollback(&path).await;
    harness.files.put("/in/keep.txt", b"keep me");
    let kept_upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/keep.txt")],
            encryption: None,
        })
        .await;
    let kept = match common::completed(&kept_upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    let swept = pending_upload_node(&path);
    {
        let mut database = db::Database::open(&path).unwrap();
        inject_terminal_upload_journal(
            &mut database,
            kept,
            storage::UploadState::RolledBack,
            [51u8; 16],
            Timestamp { unix_ms: common::START_MS + 30 },
        );
    }
    let restarted = harness.restart(path.clone(), 0);
    drop(harness);
    let unlocked = restarted.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    restarted.app.recover_interrupted().await.unwrap();
    let database = db::Database::open(&path).unwrap();
    assert!(
        database.node(swept).unwrap().is_none(),
        "a pending node behind a rolled-back upload journal is swept"
    );
    assert!(
        database.node(kept).unwrap().is_some(),
        "a complete node behind a rolled-back upload journal is not swept"
    );
}

async fn pending_node_with_uploaded_part(
    path: &std::path::Path,
) -> (common::Harness, NodeId, types::PartRecord) {
    let harness = harness_with_blocked_rollback(path).await;
    harness.files.put("/in/committed.txt", b"a durable upload source");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/committed.txt")],
            encryption: None,
        })
        .await;
    let file = match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    let part = db::Database::open(path).unwrap().parts(file).unwrap()[0].clone();
    (harness, pending_upload_node(path), part)
}

#[tokio::test]
async fn restart_recovery_rolls_forward_a_pending_vault_committed_upload() {
    let path = common::temp_database_path();
    let (harness, pending, part) = pending_node_with_uploaded_part(&path).await;
    {
        let mut database = db::Database::open(&path).unwrap();
        for entry in database.journal_entries(Some(db::JournalKind::Upload)).unwrap() {
            database.remove_journal_entry(entry.operation_id).unwrap();
        }
    }
    let operation = storage::OperationId::from_bytes([71u8; 16]);
    let request_id = RequestId::from_uuid(Uuid::from_bytes(*operation.as_bytes()));
    let now = Timestamp { unix_ms: common::START_MS + 50 };
    inject_upload_journal(
        &path,
        operation,
        request_id,
        pending,
        &part,
        storage::UploadState::VaultCommitted,
        None,
        now,
        true,
    );
    let report = harness.app.recover_interrupted().await.unwrap();
    assert_eq!(report.errors, 0);
    let database = db::Database::open(&path).unwrap();
    assert_eq!(
        database.node(pending).unwrap().expect("the upload node").record.status,
        NodeStatus::Complete,
        "a vault-committed upload completes its pending node"
    );
    assert!(
        database.journal_entry(request_id).unwrap().is_none(),
        "a finished upload journal is removed"
    );
    assert!(
        database.reservations().unwrap().is_empty(),
        "a finished upload journal releases its reservations"
    );
}

#[tokio::test]
async fn restart_recovery_keeps_a_node_behind_a_complete_upload_journal() {
    let path = common::temp_database_path();
    let harness = harness_with_blocked_rollback(&path).await;
    let kept = pending_upload_node(&path);
    {
        let mut database = db::Database::open(&path).unwrap();
        let entry = database
            .journal_entries(Some(db::JournalKind::Upload))
            .unwrap()
            .into_iter()
            .next()
            .expect("the rolled-back journal");
        database.remove_journal_entry(entry.operation_id).unwrap();
        inject_terminal_upload_journal(
            &mut database,
            kept,
            storage::UploadState::Complete,
            [52u8; 16],
            Timestamp { unix_ms: common::START_MS + 31 },
        );
    }
    let restarted = harness.restart(path.clone(), 0);
    drop(harness);
    let unlocked = restarted.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    restarted.app.recover_interrupted().await.unwrap();
    let database = db::Database::open(&path).unwrap();
    assert!(
        database.node(kept).unwrap().is_some(),
        "a complete upload journal rolls the node forward instead of sweeping it"
    );
}

#[tokio::test]
async fn restart_recovery_deletes_leftover_parts_of_a_rolled_back_upload() {
    let path = common::temp_database_path();
    let harness = harness_with_blocked_rollback(&path).await;
    harness.files.put("/in/leaked.txt", b"a leaked upload part");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/leaked.txt")],
            encryption: None,
        })
        .await;
    let file = match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    let part = db::Database::open(&path).unwrap().parts(file).unwrap()[0].clone();
    let vault_id = db::Database::open(&path).unwrap().vault_id().unwrap().expect("vault id");
    let credentials = master_credentials(&harness, vault_id).await;
    harness
        .factory
        .arm_failure(credentials.as_bytes(), "delete_object", "provider.delete.not_found", None)
        .expect("arm the delete failure");
    let deleted = harness.submit_and_wait(Command::Delete { node_id: file }).await;
    assert!(matches!(common::completed(&deleted), CommandResult::Deleted { .. }));
    {
        let provider = harness.factory.restore(credentials.as_bytes()).unwrap();
        provider
            .stat(&part.provider_object_id)
            .await
            .expect("a not-found delete leaves the object behind");
    }
    let pending = pending_upload_node(&path);
    inject_applied_rolled_back_upload(
        &path,
        storage::OperationId::from_bytes([53u8; 16]),
        pending,
        &part,
        Timestamp { unix_ms: common::START_MS + 32 },
    );
    let restarted = harness.restart(path.clone(), 0);
    drop(harness);
    let unlocked = restarted.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    let report = restarted.app.recover_interrupted().await.unwrap();
    assert_eq!(report.errors, 0);
    let database = db::Database::open(&path).unwrap();
    assert!(
        database.node(pending).unwrap().is_none(),
        "a pending node behind a rolled-back upload journal is swept"
    );
    drop(database);
    let provider = restarted.factory.restore(credentials.as_bytes()).unwrap();
    let error = provider
        .stat(&part.provider_object_id)
        .await
        .expect_err("the leftover part object is deleted");
    assert_eq!(error.code(), "provider.stat.not_found");
}

#[tokio::test]
async fn a_not_found_part_delete_counts_as_a_successful_upload_rollback() {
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
    let mut part = db::Database::open(&path).unwrap().parts(file).unwrap()[0].clone();
    part.provider_object_id = types::ProviderObjectId::parse_bytes(b"orphan-part").unwrap();
    let restarted = harness.restart(path.clone(), 1);
    drop(harness);
    let operation = storage::OperationId::from_bytes([33u8; 16]);
    let request_id = RequestId::from_uuid(Uuid::from_bytes(*operation.as_bytes()));
    let credentials = restarted
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, part.account_id))
        .unwrap()
        .unwrap();
    restarted
        .factory
        .arm_failure(credentials.as_bytes(), "delete_object", "provider.delete.not_found", None)
        .unwrap();
    inject_upload_journal(
        &path,
        operation,
        request_id,
        NodeId::from_uuid(Uuid::new_v4()),
        &part,
        storage::UploadState::Uploading,
        None,
        Timestamp { unix_ms: common::START_MS + 12 },
        true,
    );
    let unlocked = restarted.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    let report = restarted.app.recover_interrupted().await.unwrap();
    assert_eq!(report.errors, 0);
    assert_eq!(report.uploads_rolled_back, 1);
    let database = db::Database::open(&path).unwrap();
    assert_eq!(
        database.journal_entry(request_id).unwrap().unwrap().state,
        db::JournalState::Applied
    );
    assert!(database.reservations().unwrap().is_empty());
}

#[tokio::test]
async fn deleting_folder_records_distinct_delete_journals() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let folder = match common::completed(
        &harness
            .submit_and_wait(Command::CreateFolder {
                parent_id: root_id(),
                name: "batch".to_owned(),
            })
            .await,
    ) {
        CommandResult::FolderCreated { folder } => folder.node_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.files.put("/in/first.txt", b"first file contents");
    harness.files.put("/in/second.txt", b"second file contents");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: folder,
            paths: vec![PathBuf::from("/in/first.txt"), PathBuf::from("/in/second.txt")],
            encryption: None,
        })
        .await;
    assert!(matches!(common::completed(&upload), CommandResult::UploadCompleted { .. }));
    let deleted = harness.submit_and_wait(Command::Delete { node_id: folder }).await;
    assert!(matches!(common::completed(&deleted), CommandResult::Deleted { .. }));
    drop(harness);

    let database = db::Database::open(&path).unwrap();
    let journals = database.journal_entries(Some(db::JournalKind::Delete)).unwrap();
    assert_eq!(journals.len(), 2);
    assert_ne!(journals[0].operation_id, journals[1].operation_id);
}

#[tokio::test]
async fn startup_recovery_abandons_an_interrupted_master_move() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let request_id = RequestId::from_uuid(Uuid::new_v4());
    {
        let mut database = db::Database::open(&path).unwrap();
        database
            .append_journal(
                request_id,
                db::JournalKind::MasterAccountMove,
                b"interrupted",
                Timestamp { unix_ms: common::START_MS },
            )
            .unwrap();
    }
    harness.app.recover_interrupted().await.unwrap();
    let database = db::Database::open(&path).unwrap();
    let entries = database.journal_entries(Some(db::JournalKind::MasterAccountMove)).unwrap();
    assert!(
        entries.iter().all(|entry| entry.state != db::JournalState::Pending),
        "recovery must not leave the master move pending"
    );
}

#[tokio::test]
async fn startup_recovery_clears_an_unfinished_recovery_set() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path, 1);
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let keys = match common::completed(&created) {
        CommandResult::VaultCreated { recovery_keys, .. } => recovery_keys.clone().unwrap(),
        other => panic!("unexpected result {other:?}"),
    };
    let unlocked = harness
        .submit_and_wait(Command::UnlockWithRecoveryKey {
            recovery_key: keys.keys()[0].clone(),
            new_password: SecretString::new(common::NEW_PASSWORD),
        })
        .await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    harness.app.recover_interrupted().await.unwrap();
    let regenerated = harness
        .submit_and_wait(Command::RegenerateRecoveryKeys {
            password: SecretString::new(common::NEW_PASSWORD),
        })
        .await;
    assert!(
        matches!(common::completed(&regenerated), CommandResult::RecoveryKeysRegenerated { .. }),
        "{regenerated:?}"
    );
}

fn seed_journals_beyond_the_retained_bound(path: &std::path::Path) -> RequestId {
    let mut database = db::Database::open(path).unwrap();
    let base = common::START_MS + 1_000;
    for index in 0..=db::JOURNAL_RETAINED_ROWS as i64 {
        let request_id = RequestId::from_uuid(Uuid::new_v4());
        let at = Timestamp { unix_ms: base + index };
        database.append_journal(request_id, db::JournalKind::VaultApply, b"applied", at).unwrap();
        database.mark_journal_applied(request_id, at).unwrap();
    }
    let pending_id = RequestId::from_uuid(Uuid::new_v4());
    database
        .append_journal(
            pending_id,
            db::JournalKind::VaultApply,
            b"pending",
            Timestamp { unix_ms: base },
        )
        .unwrap();
    pending_id
}

fn assert_journal_bounded_and_pending_kept(path: &std::path::Path, pending_id: RequestId) {
    let database = db::Database::open(path).unwrap();
    let entries = database.journal_entries(None).unwrap();
    let applied = entries.iter().filter(|entry| entry.state == db::JournalState::Applied).count();
    assert!(
        applied <= db::JOURNAL_RETAINED_ROWS,
        "applied journal rows stay bounded, got {applied}"
    );
    let pending = database.journal_entry(pending_id).unwrap().expect("the pending row survives");
    assert_eq!(pending.state, db::JournalState::Pending);
}

#[tokio::test]
async fn startup_prune_bounds_applied_journals_and_keeps_pending() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let pending_id = seed_journals_beyond_the_retained_bound(&path);
    harness.app.recover_interrupted().await.unwrap();
    assert_journal_bounded_and_pending_kept(&path, pending_id);
}

#[tokio::test]
async fn post_command_maintenance_bounds_applied_journals_and_keeps_pending() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let pending_id = seed_journals_beyond_the_retained_bound(&path);
    let folder = harness
        .submit_and_wait(Command::CreateFolder { parent_id: root_id(), name: "pruned".to_owned() })
        .await;
    assert!(matches!(common::completed(&folder), CommandResult::FolderCreated { .. }));
    assert_journal_bounded_and_pending_kept(&path, pending_id);
}

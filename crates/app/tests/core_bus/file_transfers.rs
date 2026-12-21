use super::*;

async fn upload_thumbnail_file(harness: &common::Harness) -> NodeId {
    harness.files.put("/in/pixel.png", include_bytes!("../fixtures/pixel.png"));
    let events = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/pixel.png")],
            encryption: None,
        })
        .await;
    match common::completed(&events) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    }
}

#[tokio::test]
async fn deleting_a_file_removes_its_cached_thumbnail() {
    let harness = common::build_harness_with_config(common::thumbnail_upload_config());
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let node_id = upload_thumbnail_file(&harness).await;
    let thumbnail = common::cache_path(&format!("thumbs/{node_id}.thumb"));
    assert!(harness.files.get(&thumbnail).is_some());
    let events = harness.submit_and_wait(Command::Delete { node_id }).await;
    assert!(matches!(common::completed(&events), CommandResult::Deleted { .. }));
    assert!(harness.files.get(&thumbnail).is_none());
}

#[tokio::test]
async fn the_startup_sweep_prunes_unreferenced_thumbnails_and_keeps_unknown_files() {
    let path = common::temp_database_path();
    let harness =
        common::build_harness_at_with_config(path.clone(), common::thumbnail_upload_config());
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let node_id = upload_thumbnail_file(&harness).await;
    let referenced = common::cache_path(&format!("thumbs/{node_id}.thumb"));
    let orphan = common::cache_path(&format!("thumbs/{}.thumb", Uuid::new_v4()));
    let unknown = common::cache_path("thumbs/notes.txt");
    harness.files.put(&orphan, b"orphan");
    harness.files.put(&unknown, b"unknown");
    assert!(harness.files.get(&referenced).is_some());
    let restarted = harness.restart(path, 0);
    drop(harness);
    assert!(restarted.files.get(&referenced).is_some());
    assert!(restarted.files.get(&orphan).is_none());
    assert!(restarted.files.get(&unknown).is_some());
}

#[tokio::test]
async fn folder_lifecycle_round_trips_through_the_bus() {
    let harness = ready_harness().await;
    let events = harness
        .submit_and_wait(Command::CreateFolder { parent_id: root_id(), name: "Docs".to_owned() })
        .await;
    let folder = match common::completed(&events) {
        CommandResult::FolderCreated { folder } => folder.clone(),
        other => panic!("unexpected result {other:?}"),
    };
    assert_eq!(folder.name, "Docs");
    let events = harness
        .submit_and_wait(Command::Rename { node_id: folder.node_id, new_name: "Papers".to_owned() })
        .await;
    assert!(matches!(common::completed(&events), CommandResult::Renamed { .. }));
    let events = harness
        .submit_and_wait(Command::CreateFolder { parent_id: root_id(), name: "Other".to_owned() })
        .await;
    let other = match common::completed(&events) {
        CommandResult::FolderCreated { folder } => folder.clone(),
        other => panic!("unexpected result {other:?}"),
    };
    let events = harness
        .submit_and_wait(Command::Move { node_id: folder.node_id, new_parent_id: other.node_id })
        .await;
    assert!(matches!(common::completed(&events), CommandResult::Moved { .. }));
    match harness.query(Query::ListFolder { parent_id: other.node_id }).await {
        QueryReply::Ok(QueryResult::FolderListing(listing)) => {
            assert_eq!(listing.entries.len(), 1);
            assert_eq!(listing.entries[0].name, "Papers");
        }
        other => panic!("unexpected reply {other:?}"),
    }
    let events = harness.submit_and_wait(Command::Delete { node_id: other.node_id }).await;
    assert!(matches!(common::completed(&events), CommandResult::Deleted { .. }));
    match harness.query(Query::ListFolder { parent_id: root_id() }).await {
        QueryReply::Ok(QueryResult::FolderListing(listing)) => assert!(listing.entries.is_empty()),
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn thumbnail_query_reports_absence_for_a_file_without_one() {
    let harness = ready_harness().await;
    harness.files.put("/in/notes.txt", b"a plain text file");
    let events = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/notes.txt")],
            encryption: None,
        })
        .await;
    let node_id = match common::completed(&events) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    match harness.query(Query::GetThumbnail { node_id }).await {
        QueryReply::Ok(QueryResult::Thumbnail(thumbnail)) => {
            assert_eq!(thumbnail.node_id, node_id);
            assert!(thumbnail.image.is_none());
        }
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn thumbnail_query_returns_the_cached_jpeg_for_an_image() {
    let harness = common::build_harness_with_config(common::thumbnail_upload_config());
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    harness.files.put("/in/pixel.png", include_bytes!("../fixtures/pixel.png"));
    let events = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/pixel.png")],
            encryption: None,
        })
        .await;
    let uploaded = match common::completed(&events) {
        CommandResult::UploadCompleted { files } => files.clone(),
        other => panic!("unexpected result {other:?}"),
    };
    assert!(uploaded[0].has_thumbnail);
    match harness.query(Query::GetThumbnail { node_id: uploaded[0].node_id }).await {
        QueryReply::Ok(QueryResult::Thumbnail(thumbnail)) => {
            let image = thumbnail.image.expect("thumbnail bytes");
            assert!(image.starts_with(&[0xFF, 0xD8]));
            assert!(!image.is_empty());
        }
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn a_thumbnail_cache_write_failure_keeps_the_vault_usable() {
    let harness = common::build_harness_with_config(common::thumbnail_upload_config());
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    harness.files.fail_write(&common::cache_path("thumbs"));
    harness.files.put("/in/pixel.png", include_bytes!("../fixtures/pixel.png"));
    let events = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/pixel.png")],
            encryption: None,
        })
        .await;
    let uploaded = match common::completed(&events) {
        CommandResult::UploadCompleted { files } => files.clone(),
        other => panic!("unexpected result {other:?}"),
    };
    let thumbnail = common::cache_path(&format!("thumbs/{}.thumb", uploaded[0].node_id));
    assert!(harness.files.get(&thumbnail).is_none(), "the thumbnail write must fail");
    let events = harness
        .submit_and_wait(Command::CreateFolder { parent_id: root_id(), name: "After".to_owned() })
        .await;
    assert!(matches!(common::completed(&events), CommandResult::FolderCreated { .. }));
}
#[tokio::test]
async fn thumbnail_query_rejects_a_folder() {
    let harness = ready_harness().await;
    let events = harness
        .submit_and_wait(Command::CreateFolder { parent_id: root_id(), name: "Docs".to_owned() })
        .await;
    let node_id = match common::completed(&events) {
        CommandResult::FolderCreated { folder } => folder.node_id,
        other => panic!("unexpected result {other:?}"),
    };
    match harness.query(Query::GetThumbnail { node_id }).await {
        QueryReply::Failed(error) => assert_eq!(error.code.as_str(), "app.node.not_file"),
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn thumbnail_query_rejects_an_unknown_node() {
    let harness = ready_harness().await;
    let node_id = NodeId::from_uuid(Uuid::new_v4());
    match harness.query(Query::GetThumbnail { node_id }).await {
        QueryReply::Failed(error) => assert_eq!(error.code.as_str(), "app.node.not_found"),
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn plain_upload_download_and_delete_round_trip_bytes() {
    let harness = ready_harness().await;
    let content = b"the quick brown fox jumps over the lazy dog";
    harness.files.put("/in/report.txt", content);
    let events = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/report.txt")],
            encryption: None,
        })
        .await;
    let uploaded = match common::completed(&events) {
        CommandResult::UploadCompleted { files } => files.clone(),
        other => panic!("unexpected result {other:?}"),
    };
    assert_eq!(uploaded.len(), 1);
    assert_eq!(uploaded[0].name, "report.txt");
    assert_eq!(uploaded[0].status, types::NodeStatus::Complete);
    assert_eq!(uploaded[0].part_count, 1);
    match harness.query(Query::GetFile { file_id: uploaded[0].node_id }).await {
        QueryReply::Ok(QueryResult::File(detail)) => {
            assert_eq!(detail.node.size_bytes, Some(content.len() as u64));
            assert_eq!(detail.node.encryption_mode, Some(EncryptionMode::Plain));
        }
        other => panic!("unexpected reply {other:?}"),
    }
    let events = harness
        .submit_and_wait(Command::DownloadFile {
            file_id: uploaded[0].node_id,
            destination: PathBuf::from("/out/report.txt"),
        })
        .await;
    assert!(matches!(common::completed(&events), CommandResult::DownloadCompleted { .. }));
    assert_eq!(harness.files.get("/out/report.txt").as_deref(), Some(content.as_slice()));
    let events = harness.submit_and_wait(Command::Delete { node_id: uploaded[0].node_id }).await;
    assert!(matches!(common::completed(&events), CommandResult::Deleted { .. }));
    match harness.query(Query::ListFolder { parent_id: root_id() }).await {
        QueryReply::Ok(QueryResult::FolderListing(listing)) => assert!(listing.entries.is_empty()),
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn stored_mime_comes_from_the_file_name_not_the_content() {
    let harness = ready_harness().await;
    harness.files.put("/in/README.md", b"# notes");
    harness.files.put("/in/notes.txt", include_bytes!("../fixtures/pixel.png"));
    let events = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/README.md"), PathBuf::from("/in/notes.txt")],
            encryption: None,
        })
        .await;
    let uploaded = match common::completed(&events) {
        CommandResult::UploadCompleted { files } => files.clone(),
        other => panic!("unexpected result {other:?}"),
    };
    let expected = ["text/markdown", "text/plain"];
    for (file, mime) in uploaded.iter().zip(expected) {
        match harness.query(Query::GetFile { file_id: file.node_id }).await {
            QueryReply::Ok(QueryResult::File(detail)) => {
                assert_eq!(detail.mime_type.as_deref(), Some(mime));
            }
            other => panic!("unexpected reply {other:?}"),
        }
    }
}
#[tokio::test]
async fn a_streamed_upload_and_download_leave_no_partial_file() {
    let harness = ready_harness().await;
    let content: Vec<u8> = (0..32u8).collect();
    harness.files.put("/in/large.bin", &content);
    let events = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/large.bin")],
            encryption: Some(EncryptionMode::Encrypted),
        })
        .await;
    let uploaded = match common::completed(&events) {
        CommandResult::UploadCompleted { files } => files.clone(),
        other => panic!("unexpected result {other:?}"),
    };
    assert_eq!(uploaded[0].size_bytes, Some(content.len() as u64));
    let events = harness
        .submit_and_wait(Command::DownloadFile {
            file_id: uploaded[0].node_id,
            destination: PathBuf::from("/out/large.bin"),
        })
        .await;
    let written = match common::completed(&events) {
        CommandResult::DownloadCompleted { bytes_written, .. } => *bytes_written,
        other => panic!("unexpected result {other:?}"),
    };
    assert_eq!(written, content.len() as u64);
    assert_eq!(harness.files.get("/out/large.bin").as_deref(), Some(content.as_slice()));
    assert!(harness.files.get("/out/large.bin.unifs-part").is_none());
}
#[tokio::test]
async fn encrypted_upload_is_not_readable_and_decrypts_on_download() {
    let harness = ready_harness().await;
    let content = b"secret payload that must not appear in the cloud object";
    harness.files.put("/in/secret.bin", content);
    let events = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/secret.bin")],
            encryption: Some(EncryptionMode::Encrypted),
        })
        .await;
    let uploaded = match common::completed(&events) {
        CommandResult::UploadCompleted { files } => files.clone(),
        other => panic!("unexpected result {other:?}"),
    };
    match harness.query(Query::GetFile { file_id: uploaded[0].node_id }).await {
        QueryReply::Ok(QueryResult::File(detail)) => {
            assert_eq!(detail.node.encryption_mode, Some(EncryptionMode::Encrypted));
        }
        other => panic!("unexpected reply {other:?}"),
    }
    let events = harness
        .submit_and_wait(Command::DownloadFile {
            file_id: uploaded[0].node_id,
            destination: PathBuf::from("/out/secret.bin"),
        })
        .await;
    assert!(matches!(common::completed(&events), CommandResult::DownloadCompleted { .. }));
    assert_eq!(harness.files.get("/out/secret.bin").as_deref(), Some(content.as_slice()));
}
#[tokio::test]
async fn encryption_default_applies_to_new_uploads() {
    let harness = ready_harness().await;
    let events = harness
        .submit_and_wait(Command::SetEncryptionDefault { mode: EncryptionMode::Encrypted })
        .await;
    assert!(matches!(common::completed(&events), CommandResult::EncryptionDefaultSet { .. }));
    match harness.query(Query::GetSettings).await {
        QueryReply::Ok(QueryResult::Settings(settings)) => {
            assert_eq!(settings.encryption_default, EncryptionMode::Encrypted);
        }
        other => panic!("unexpected reply {other:?}"),
    }
    harness.files.put("/in/default.txt", b"default mode");
    let events = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/default.txt")],
            encryption: None,
        })
        .await;
    let uploaded = match common::completed(&events) {
        CommandResult::UploadCompleted { files } => files.clone(),
        other => panic!("unexpected result {other:?}"),
    };
    match harness.query(Query::GetFile { file_id: uploaded[0].node_id }).await {
        QueryReply::Ok(QueryResult::File(detail)) => {
            assert_eq!(detail.node.encryption_mode, Some(EncryptionMode::Encrypted));
        }
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn replayed_request_identifier_returns_the_cached_terminal_event() {
    let harness = common::build_harness();
    let request_id = harness.request_id();
    let first = harness.submit_and_wait_with_id(request_id, connect_command()).await;
    let account_id = match common::completed(&first) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let second = harness.submit_and_wait_with_id(request_id, connect_command()).await;
    match common::completed(&second) {
        CommandResult::AccountConnected { account } => assert_eq!(account.account_id, account_id),
        other => panic!("unexpected result {other:?}"),
    }
    let events = harness.submit_and_wait(create_command()).await;
    assert!(matches!(common::completed(&events), CommandResult::VaultCreated { .. }));
    match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => assert_eq!(list.accounts.len(), 1),
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn cancellation_reports_unknown_and_finished_operations() {
    let harness = common::build_harness();
    let events = harness
        .submit_and_wait(Command::CancelOperation { target_request_id: harness.request_id() })
        .await;
    assert_eq!(common::failed(&events).code.as_str(), "app.operation.not_found");
    let request_id = harness.request_id();
    harness.submit_and_wait_with_id(request_id, connect_command()).await;
    let events =
        harness.submit_and_wait(Command::CancelOperation { target_request_id: request_id }).await;
    assert_eq!(common::failed(&events).code.as_str(), "app.operation.finished");
}
#[tokio::test]
async fn provider_failures_map_to_stable_codes_kinds_and_context() {
    let harness = common::build_harness();
    let connected = harness.submit_and_wait(connect_command()).await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let slot = CredentialSlot::oauth_account(vault_id, account_id);
    let credentials = harness.credstore.load(&slot).unwrap().unwrap();
    harness
        .factory
        .arm_failure(credentials.as_bytes(), "begin_upload", "provider.quota_exceeded", Some(1500))
        .unwrap();
    harness.files.put("/in/blocked.txt", b"blocked");
    let events = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/blocked.txt")],
            encryption: None,
        })
        .await;
    let error = common::failed(&events);
    assert_eq!(error.code.as_str(), "provider.quota_exceeded");
    assert_eq!(error.kind, types::ErrorKind::QuotaExceeded);
    assert_eq!(error.context.retry_after_ms, Some(1500));
    match harness.query(Query::ListFolder { parent_id: root_id() }).await {
        QueryReply::Ok(QueryResult::FolderListing(listing)) => assert!(listing.entries.is_empty()),
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn search_stats_and_operations_reflect_committed_work() {
    let harness = ready_harness().await;
    harness.files.put("/in/quarterly-report.txt", b"numbers");
    let events = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/quarterly-report.txt")],
            encryption: None,
        })
        .await;
    assert!(matches!(common::completed(&events), CommandResult::UploadCompleted { .. }));
    match harness.query(Query::Search { text: "quarterly".to_owned(), limit: None }).await {
        QueryReply::Ok(QueryResult::SearchResults(results)) => {
            assert_eq!(results.matches.len(), 1);
            assert_eq!(results.text, "quarterly");
        }
        other => panic!("unexpected reply {other:?}"),
    }
    match harness.query(Query::GetStorageStats).await {
        QueryReply::Ok(QueryResult::StorageStats(stats)) => {
            assert!(stats.total_capacity_bytes > 0);
            assert!(stats.used_capacity_bytes > 0);
            assert_eq!(
                stats.available_bytes,
                stats.total_capacity_bytes - stats.used_capacity_bytes
            );
            assert_eq!(stats.accounts.len(), 1);
            assert!(stats.accounts[0].used_capacity_bytes > 0);
            assert_eq!(stats.accounts[0].reserved_bytes, 0);
        }
        other => panic!("unexpected reply {other:?}"),
    }
    match harness.query(Query::GetOperations).await {
        QueryReply::Ok(QueryResult::Operations(list)) => {
            assert!(list.operations.iter().any(|operation| {
                operation.kind == protocol::OperationKind::UploadFiles
                    && operation.state == protocol::OperationState::Completed
            }));
        }
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn sync_state_events_report_pending_local_work() {
    let harness = ready_harness().await;
    harness.files.put("/in/pending.txt", b"data");
    let mut events = harness.app.handle();
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/pending.txt")],
            encryption: None,
        })
        .await;
    assert!(matches!(common::completed(&upload), CommandResult::UploadCompleted { .. }));
    let mut saw_running = false;
    let mut saw_drained = false;
    while let Ok(Some(event)) = events.try_next_event() {
        if let GlobalEvent::SyncStateChanged(change) = event {
            if change.pending_local_changes == 1 {
                saw_running = true;
            }
            if saw_running && change.pending_local_changes == 0 {
                saw_drained = true;
            }
        }
    }
    assert!(saw_running, "an upload in flight should report one pending local change");
    assert!(saw_drained, "the finished upload should report no pending local changes");
}
#[tokio::test]
async fn a_failed_password_attempt_leaves_no_pending_journal() {
    let harness = ready_harness().await;
    let wrong = harness
        .submit_and_wait(Command::ChangePassword {
            current_password: SecretString::new("not the password"),
            new_password: SecretString::new(common::NEW_PASSWORD.to_owned()),
        })
        .await;
    let _ = common::failed(&wrong);
    match harness
        .app
        .resume_password_change(
            &SecretString::new(common::PASSWORD.to_owned()),
            &SecretString::new(common::NEW_PASSWORD.to_owned()),
        )
        .await
    {
        Err(error) => assert_eq!(error.code(), "app.operation.not_found"),
        Ok(_) => panic!("a failed attempt must not leave a pending password journal"),
    }
}
#[tokio::test]
async fn polling_applies_a_remote_change_record_and_broadcasts_sync_state() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let account_id = accounts[0].account_id;
    let slot = CredentialSlot::oauth_account(vault_id, account_id);
    let credentials = harness.credstore.load(&slot).unwrap().unwrap();
    let provider = harness.factory.restore(credentials.as_bytes()).unwrap();
    let vault_location = provider.ensure_location(LocationKind::Vault).await.unwrap();
    let keys_blob = harness.credstore.load(&CredentialSlot::vault_keys(vault_id)).unwrap().unwrap();
    let keys = decode_keys_blob(keys_blob.as_bytes()).unwrap();
    let key = keys.key_for_version(KeyPurpose::Vault, KeyVersion(1)).unwrap();
    let folder_id = NodeId::from_uuid(Uuid::new_v4());
    let record = ChangeRecordHeader {
        vault_id,
        revision: VaultRevision(1),
        base_revision: VaultRevision(0),
        device_id: DeviceId::from_uuid(Uuid::new_v4()),
        created_at: Timestamp { unix_ms: common::START_MS + 1 },
        operations: vec![VaultOp::NodeCreated {
            record: NodeRecord {
                node_id: folder_id,
                parent_id: Some(root_id()),
                kind: NodeKind::Folder,
                name: "Remote".to_owned(),
                created_at: Timestamp { unix_ms: common::START_MS + 1 },
                modified_at: Timestamp { unix_ms: common::START_MS + 1 },
                mime_type: None,
                size_bytes: None,
                stored_size_bytes: None,
                encryption_mode: EncryptionMode::Plain,
                key_version: KeyVersion(1),
                provider_hash: None,
                app_hash: None,
                status: NodeStatus::Complete,
                media_metadata: None,
                inline_thumbnail: None,
            },
        }],
    };
    let name = ChangeRecordName::from_suffix(VaultRevision(1), [1, 2, 3, 4]);
    let mut rng = testkit::build_fixed_rng(7);
    let bytes = vault::encode_change_record(
        &name,
        &record,
        key,
        KeyVersion(1),
        &vault::EncodeOptions::new(1_048_576, 3),
        &mut rng,
    )
    .unwrap();
    let object_name = ObjectName::from_bytes(name.to_string().as_bytes()).unwrap();
    let mime = MimeType::from_bytes(b"application/octet-stream").unwrap();
    sync::upload_object(
        &*provider,
        &vault_location,
        &object_name,
        &bytes,
        &mime,
        &CancelFlag::new(),
    )
    .await
    .unwrap();
    let mut events = harness.app.handle();
    while events.try_next_event().ok().flatten().is_some() {}
    let mut seen_sync = false;
    let mut seen_folder = false;
    for _ in 0..200 {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        if !seen_folder {
            if let QueryReply::Ok(QueryResult::FolderListing(listing)) =
                harness.query(Query::ListFolder { parent_id: root_id() }).await
            {
                seen_folder = listing.entries.iter().any(|entry| entry.name == "Remote");
            }
        }
        while let Ok(Some(event)) = events.try_next_event() {
            if let GlobalEvent::SyncStateChanged(change) = event {
                if change.state == SyncState::Idle
                    && change.last_synced_revision == Some(VaultRevision(1))
                {
                    seen_sync = true;
                }
            }
        }
        if seen_sync && seen_folder {
            break;
        }
    }
    assert!(seen_folder, "the remote folder should appear");
    assert!(seen_sync, "a sync state event should report revision one");
}

#[tokio::test]
async fn a_download_with_a_missing_file_key_version_fails_clearly() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.files.put("/in/secret.bin", b"secret payload");
    let events = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/secret.bin")],
            encryption: Some(EncryptionMode::Encrypted),
        })
        .await;
    let uploaded = match common::completed(&events) {
        CommandResult::UploadCompleted { files } => files.clone(),
        other => panic!("unexpected result {other:?}"),
    };
    let slot = CredentialSlot::vault_keys(vault_id);
    let blob = harness.credstore.load(&slot).expect("keys load").expect("keys present");
    let keys = decode_keys_blob(blob.as_bytes()).expect("keys decode");
    let vault_keys = keys
        .vault_keys()
        .iter()
        .map(|entry| crypto::VersionedKey::new(entry.version(), entry.key().duplicate()))
        .collect();
    let file_keys = keys
        .file_keys()
        .iter()
        .map(|entry| {
            crypto::VersionedKey::new(KeyVersion(entry.version().0 + 1), entry.key().duplicate())
        })
        .collect();
    let replaced = crypto::EnvelopeKeys::new(vault_keys, file_keys).expect("replaced keys");
    let encoded = crypto::encode_keys_blob(&replaced).expect("keys encode");
    harness
        .credstore
        .store(&slot, &credstore::SecretBytes::new(encoded.expose().to_vec()))
        .expect("keys store");
    let events = harness
        .submit_and_wait(Command::DownloadFile {
            file_id: uploaded[0].node_id,
            destination: PathBuf::from("/out/secret.bin"),
        })
        .await;
    let error = common::failed(&events);
    assert_eq!(error.code.as_str(), "crypto.integrity.key_version");
}

#[tokio::test]
async fn an_upload_with_a_missing_path_uploads_nothing() {
    let harness = ready_harness().await;
    harness.files.put("/in/present.txt", b"present");
    let events = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/present.txt"), PathBuf::from("/in/missing.txt")],
            encryption: None,
        })
        .await;
    let error = common::failed(&events);
    assert_eq!(error.code.as_str(), "app.file.read");
    match harness.query(Query::ListFolder { parent_id: root_id() }).await {
        QueryReply::Ok(QueryResult::FolderListing(listing)) => assert!(
            listing.entries.is_empty(),
            "a failed upload must not keep files: {:?}",
            listing.entries
        ),
        other => panic!("unexpected reply {other:?}"),
    }
}

#[tokio::test]
async fn a_clear_then_set_in_one_record_keeps_the_thumbnail_file() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let account_id = accounts[0].account_id;
    let slot = CredentialSlot::oauth_account(vault_id, account_id);
    let credentials = harness.credstore.load(&slot).unwrap().unwrap();
    let provider = harness.factory.restore(credentials.as_bytes()).unwrap();
    let vault_location = provider.ensure_location(LocationKind::Vault).await.unwrap();
    let keys_blob = harness.credstore.load(&CredentialSlot::vault_keys(vault_id)).unwrap().unwrap();
    let keys = decode_keys_blob(keys_blob.as_bytes()).unwrap();
    let key = keys.key_for_version(KeyPurpose::Vault, KeyVersion(1)).unwrap();
    let node_id = NodeId::from_uuid(Uuid::new_v4());
    let at = Timestamp { unix_ms: common::START_MS + 1 };
    let payload = ChangeRecordHeader {
        vault_id,
        revision: VaultRevision(1),
        base_revision: VaultRevision(0),
        device_id: DeviceId::from_uuid(Uuid::new_v4()),
        created_at: at,
        operations: vec![
            VaultOp::NodeCreated {
                record: NodeRecord {
                    node_id,
                    parent_id: Some(root_id()),
                    kind: NodeKind::Folder,
                    name: "Thumbnails".to_owned(),
                    created_at: at,
                    modified_at: at,
                    mime_type: None,
                    size_bytes: None,
                    stored_size_bytes: None,
                    encryption_mode: EncryptionMode::Plain,
                    key_version: KeyVersion(1),
                    provider_hash: None,
                    app_hash: None,
                    status: NodeStatus::Complete,
                    media_metadata: None,
                    inline_thumbnail: Some(vec![1, 2, 3]),
                },
            },
            VaultOp::ThumbnailSet { node_id, inline_thumbnail: None },
            VaultOp::ThumbnailSet { node_id, inline_thumbnail: Some(vec![7, 8]) },
        ],
    };
    let name = ChangeRecordName::from_suffix(VaultRevision(1), [9, 9, 9, 9]);
    let mut rng = testkit::build_fixed_rng(7);
    let bytes = vault::encode_change_record(
        &name,
        &payload,
        key,
        KeyVersion(1),
        &vault::EncodeOptions::new(1_048_576, 3),
        &mut rng,
    )
    .unwrap();
    let object_name = ObjectName::from_bytes(name.to_string().as_bytes()).unwrap();
    let mime = MimeType::from_bytes(b"application/octet-stream").unwrap();
    sync::upload_object(
        &*provider,
        &vault_location,
        &object_name,
        &bytes,
        &mime,
        &CancelFlag::new(),
    )
    .await
    .unwrap();
    let thumbnail = common::cache_path(&format!("thumbs/{node_id}.thumb"));
    for _ in 0..200 {
        if harness.files.get(&thumbnail).as_deref() == Some(&[7, 8][..]) {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("the thumbnail file should survive a clear followed by a set");
}

use super::*;

#[test]
fn builder_accepts_an_injected_video_decoder() {
    let harness = common::build_harness_with_decoder(std::sync::Arc::new(NoVideoDecoder));
    assert_eq!(harness.app.protocol_version().0, 1);
}
#[tokio::test]
async fn recovery_helpers_handle_empty_and_absent_state() {
    let harness = ready_harness().await;
    let report = harness.app.recover_interrupted().await.unwrap();
    assert_eq!(report, app::RecoveryReport::default());
    let orphans = harness.app.scan_orphans().await.unwrap();
    assert!(orphans.candidates.is_empty());
    assert_eq!(
        harness.app.rollback_recovery_replacement().await.unwrap_err().code(),
        "app.operation.not_found"
    );
    assert_eq!(
        harness.app.resume_rotation(&SecretString::new(common::PASSWORD)).await.unwrap_err().code(),
        "app.operation.not_found"
    );
    assert_eq!(
        harness
            .app
            .resume_password_change(
                &SecretString::new(common::PASSWORD),
                &SecretString::new(common::NEW_PASSWORD),
            )
            .await
            .unwrap_err()
            .code(),
        "app.operation.not_found"
    );
}
#[tokio::test]
async fn an_unconfirmed_recovery_replacement_rolls_back_its_new_copies() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let (vault_id, keys) = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, recovery_keys, .. } => {
            (*vault_id, recovery_keys.clone().unwrap())
        }
        other => panic!("unexpected result {other:?}"),
    };
    let recovery = crypto::RecoveryKey::parse(keys.keys()[0].expose_secret()).unwrap();
    let lookup = crypto::derive_recovery_lookup(&recovery).unwrap().to_lower_hex();
    let request_id = RequestId::from_uuid(Uuid::new_v4());
    let payload = app::encode_key_journal_payload("user_confirmed", &[lookup]).unwrap();
    let now = Timestamp { unix_ms: common::START_MS + 40 };
    {
        let mut database = db::Database::open(&path).unwrap();
        database
            .append_journal(request_id, db::JournalKind::RecoverySetReplacement, &payload, now)
            .unwrap();
    }
    harness.app.rollback_recovery_replacement().await.unwrap();
    let database = db::Database::open(&path).unwrap();
    let entry = database.journal_entry(request_id).unwrap().unwrap();
    assert_eq!(entry.state, db::JournalState::Failed);
    let _ = vault_id;
}
#[tokio::test]
async fn the_command_queue_backpressures_to_the_bus() {
    let files = std::sync::Arc::new(common::MemoryFiles::new());
    let harness = common::build_harness_with_files_and_capacity(std::sync::Arc::clone(&files), 1);
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    files.put("/in/slow.txt", b"slow");
    let gate = files.block_reads();
    let upload = harness.submit(Command::UploadFiles {
        parent_id: root_id(),
        paths: vec![PathBuf::from("/in/slow.txt")],
        encryption: None,
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let mut rejected = None;
    for _ in 0..10 {
        let envelope = protocol::CommandEnvelope::new(
            harness.request_id(),
            Command::SetEncryptionDefault { mode: EncryptionMode::Plain },
        );
        match harness.handle.submit(envelope) {
            Ok(_) => tokio::time::sleep(std::time::Duration::from_millis(10)).await,
            Err(error) => {
                rejected = Some(error);
                break;
            }
        }
    }
    common::MemoryFiles::release_reads(&gate);
    assert!(
        matches!(rejected, Some(protocol::ProtocolError::CommandBusFull)),
        "the bus must reject work when the queue is full, got {rejected:?}"
    );
    let events = harness.wait(upload).await;
    assert!(events.last().is_some_and(|event| event.is_terminal()));
}
#[tokio::test]
async fn a_failed_download_sink_removes_the_temp_file() {
    let harness = ready_harness().await;
    harness.files.put("/in/report.txt", b"download me");
    let events = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/report.txt")],
            encryption: None,
        })
        .await;
    let file = match common::completed(&events) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.files.fail_write("/out/report.txt.unifs-part");
    let events = harness
        .submit_and_wait(Command::DownloadFile {
            file_id: file,
            destination: PathBuf::from("/out/report.txt"),
        })
        .await;
    assert_eq!(common::failed(&events).code.as_str(), "app.file.write");
    assert!(harness.files.get("/out/report.txt").is_none());
    assert!(harness.files.get("/out/report.txt.unifs-part").is_none());
}
#[tokio::test]
async fn a_missing_upload_source_fails_without_creating_a_node() {
    let harness = ready_harness().await;
    let events = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/absent.txt")],
            encryption: None,
        })
        .await;
    assert_eq!(common::failed(&events).code.as_str(), "app.file.read");
    match harness.query(Query::ListFolder { parent_id: root_id() }).await {
        QueryReply::Ok(QueryResult::FolderListing(listing)) => assert!(listing.entries.is_empty()),
        other => panic!("unexpected reply {other:?}"),
    }
}

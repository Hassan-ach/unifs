use super::*;

use std::sync::Arc;

#[test]
fn builds_a_core_handle_with_the_frozen_protocol_version() {
    let harness = common::build_harness();
    assert_eq!(harness.app.protocol_version(), PROTOCOL_VERSION);
    assert_eq!(harness.handle.protocol_version(), PROTOCOL_VERSION);
    assert_eq!(protocol::PROTOCOL_VERSION.0, 1);
}
#[tokio::test]
async fn empty_operation_list_is_served_from_the_new_core() {
    let harness = common::build_harness();
    match harness.query(Query::GetOperations).await {
        QueryReply::Ok(QueryResult::Operations(list)) => assert!(list.operations.is_empty()),
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn session_state_reports_no_vault_before_one_exists() {
    let harness = common::build_harness();
    match harness.query(Query::GetSessionState).await {
        QueryReply::Ok(QueryResult::SessionState(report)) => {
            assert_eq!(report.state, SessionState::NoVault)
        }
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn session_state_reports_unlocked_after_vault_creation() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    match harness.query(Query::GetSessionState).await {
        QueryReply::Ok(QueryResult::SessionState(report)) => {
            assert_eq!(report.state, SessionState::Unlocked)
        }
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn a_cloud_vault_in_a_connected_account_reports_locked_after_local_state_loss() {
    let stable = Arc::new(common::StableIdentityFactory::default());
    let credstore = Arc::new(credstore::MemoryCredStore::new());
    let first = common::build_harness_at_with_factory(
        common::temp_database_path(),
        &stable,
        Arc::clone(&credstore),
    );
    let connected = first.submit_and_wait(connect_command()).await;
    assert!(matches!(common::completed(&connected), CommandResult::AccountConnected { .. }));
    let created = first.submit_and_wait(create_command()).await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));
    drop(first);

    let second =
        common::build_harness_at_with_factory(common::temp_database_path(), &stable, credstore);
    let reconnected = second.submit_and_wait(connect_command()).await;
    assert!(matches!(common::completed(&reconnected), CommandResult::AccountConnected { .. }));
    match second.query(Query::GetSessionState).await {
        QueryReply::Ok(QueryResult::SessionState(report)) => {
            assert_eq!(report.state, SessionState::Locked)
        }
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn a_refused_create_upgrades_the_cached_probe_to_locked() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    harness.submit_and_wait(connect_command()).await;

    match harness.query(Query::GetSessionState).await {
        QueryReply::Ok(QueryResult::SessionState(report)) => {
            assert_eq!(report.state, SessionState::NoVault)
        }
        other => panic!("unexpected reply {other:?}"),
    }

    let account_id = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts[0].account_id,
        other => panic!("unexpected reply {other:?}"),
    };
    let bootstrap = db::Database::open(&path)
        .unwrap()
        .bootstrap_vault_id()
        .unwrap()
        .expect("bootstrap vault id");
    let credentials = harness
        .credstore
        .load(&CredentialSlot::oauth_account(bootstrap, account_id))
        .expect("credential store load")
        .expect("oauth credentials present");
    let provider = harness.factory.restore(credentials.as_bytes()).expect("provider restore");
    let vault = provider.ensure_location(LocationKind::Vault).await.expect("vault location");
    let name = ObjectName::from_bytes(b"envelope-00000000000000000001").expect("object name");
    harness
        .factory
        .insert_folder(credentials.as_bytes(), Some(&vault), &name, "2026-01-01T00:00:00Z")
        .expect("seed remote vault object");

    let failed = harness.submit_and_wait(create_command()).await;
    assert_eq!(common::failed(&failed).code.as_str(), "app.vault.exists");

    match harness.query(Query::GetSessionState).await {
        QueryReply::Ok(QueryResult::SessionState(report)) => {
            assert_eq!(report.state, SessionState::Locked)
        }
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn relaunch_restores_the_unlocked_session_without_a_password() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let restarted = harness.restart(path, 1);
    match restarted.query(Query::GetSessionState).await {
        QueryReply::Ok(QueryResult::SessionState(report)) => {
            assert_eq!(report.state, SessionState::Unlocked)
        }
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn relaunch_with_password_at_launch_stays_locked() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at_with_policy(path.clone(), 1, true);
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let restarted = harness.restart(path, 1);
    match restarted.query(Query::GetSessionState).await {
        QueryReply::Ok(QueryResult::SessionState(report)) => {
            assert_eq!(report.state, SessionState::Locked)
        }
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn settings_report_plain_encryption_before_a_vault_exists() {
    let harness = common::build_harness();
    match harness.query(Query::GetSettings).await {
        QueryReply::Ok(QueryResult::Settings(settings)) => {
            assert_eq!(settings.encryption_default, types::EncryptionMode::Plain);
            assert!(!settings.password_at_launch);
        }
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn password_at_launch_keeps_the_key_blob_out_of_the_credential_store() {
    let harness = common::build_harness_with_launch_policy(true);
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let slot = CredentialSlot::vault_keys(vault_id);
    assert!(harness.credstore.load(&slot).expect("credential store read").is_none());

    let folder = harness
        .submit_and_wait(Command::CreateFolder { parent_id: root_id(), name: "Docs".to_owned() })
        .await;
    assert!(matches!(common::completed(&folder), CommandResult::FolderCreated { .. }));

    let unlocked = harness.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    assert!(harness.credstore.load(&slot).expect("credential store read").is_none());
}

#[tokio::test]
async fn journal_query_summarizes_and_filters_entries() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
    let upload = RequestId::from_uuid(Uuid::from_u128(1));
    let delete = RequestId::from_uuid(Uuid::from_u128(2));
    let apply = RequestId::from_uuid(Uuid::from_u128(3));
    let at = |unix_ms| Timestamp { unix_ms };
    let payload = seeded_upload_payload(upload, root_id(), at(1_000));
    {
        let mut database = db::Database::open(&path).unwrap();
        database.append_journal(upload, db::JournalKind::Upload, &payload, at(1_000)).unwrap();
        database
            .append_journal(delete, db::JournalKind::Delete, b"not a journal", at(2_000))
            .unwrap();
        database.append_journal(apply, db::JournalKind::VaultApply, b"opaque", at(3_000)).unwrap();
        database.mark_journal_applied(apply, at(3_000)).unwrap();
    }

    match harness.query(Query::ListJournal { limit: None, kind: None, state: None }).await {
        QueryReply::Ok(QueryResult::Journal(list)) => {
            let ids: Vec<_> = list.entries.iter().map(|entry| entry.operation_id).collect();
            assert_eq!(ids, vec![apply, delete, upload]);
            let newest = &list.entries[0];
            assert_eq!(newest.kind, protocol::JournalKind::VaultApply);
            assert_eq!(newest.state, protocol::JournalState::Applied);
            assert_eq!(newest.created_at, at(3_000));
            assert_eq!(newest.updated_at, at(3_000));
            assert_eq!(newest.payload_state, None);
            assert_eq!(newest.payload_bytes, 6);
            assert_eq!(list.entries[1].payload_state, None);
            let upload_entry = &list.entries[2];
            assert_eq!(upload_entry.kind, protocol::JournalKind::Upload);
            assert_eq!(upload_entry.state, protocol::JournalState::Pending);
            assert_eq!(upload_entry.created_at, at(1_000));
            assert_eq!(upload_entry.updated_at, at(1_000));
            assert_eq!(upload_entry.payload_state.as_deref(), Some("uploading"));
            assert_eq!(upload_entry.payload_bytes, u32::try_from(payload.len()).unwrap());
        }
        other => panic!("unexpected reply {other:?}"),
    }

    match harness
        .query(Query::ListJournal {
            limit: Some(1),
            kind: Some(protocol::JournalKind::Upload),
            state: Some(protocol::JournalState::Pending),
        })
        .await
    {
        QueryReply::Ok(QueryResult::Journal(list)) => {
            assert_eq!(list.entries.len(), 1);
            assert_eq!(list.entries[0].operation_id, upload);
        }
        other => panic!("unexpected reply {other:?}"),
    }

    match harness.query(Query::ListJournal { limit: Some(0), kind: None, state: None }).await {
        QueryReply::Failed(error) => assert_eq!(error.code.as_str(), "app.query.limit"),
        other => panic!("unexpected reply {other:?}"),
    }
}

#[tokio::test]
async fn logs_query_reads_newest_first_and_filters() {
    let harness = common::build_harness();
    std::fs::create_dir_all(&harness.log_dir).unwrap();
    let line = |timestamp: &str, level: &str, message: &str, fields: &str| {
        format!(
            r#"{{"timestamp":"{timestamp}","level":"{level}","fields":{{"message":"{message}",{fields}}},"target":"unifsd::sync"}}"#
        )
    };
    std::fs::write(
        harness.log_dir.join("unifsd.1.jsonl"),
        format!(
            "{}\n{}\n",
            line("2026-12-20T10:00:00Z", "INFO", "old info", r#""request_id":"old-req""#),
            line("2026-12-20T10:00:01Z", "ERROR", "old error", r#""request_id":"old-req""#),
        ),
    )
    .unwrap();
    std::fs::write(
        harness.log_dir.join("unifsd.jsonl"),
        format!(
            "{}\n{}\nnot json\n{{\"timestamp\":\"2026-12-20T10:00:04Z\",\"level\":\"WARN\"",
            line("2026-12-20T10:00:02Z", "WARN", "new warn", r#""request_id":"new-req""#),
            line(
                "2026-12-20T10:00:03Z",
                "DEBUG",
                "new debug",
                r#""request_id":"new-req","bytes":12"#
            ),
        ),
    )
    .unwrap();

    match harness.query(Query::GetLogs { limit: None, level: None, contains: None }).await {
        QueryReply::Ok(QueryResult::Logs(list)) => {
            let messages: Vec<_> = list.lines.iter().map(|line| line.message.as_str()).collect();
            assert_eq!(messages, vec!["new debug", "new warn", "old error", "old info"]);
            assert_eq!(list.lines[0].level, protocol::LogLevel::Debug);
            assert_eq!(list.lines[0].fields.get("bytes").map(String::as_str), Some("12"));
            assert_eq!(list.lines[2].level, protocol::LogLevel::Error);
        }
        other => panic!("unexpected reply {other:?}"),
    }

    match harness
        .query(Query::GetLogs {
            limit: None,
            level: Some(protocol::LogLevel::Warn),
            contains: None,
        })
        .await
    {
        QueryReply::Ok(QueryResult::Logs(list)) => {
            let messages: Vec<_> = list.lines.iter().map(|line| line.message.as_str()).collect();
            assert_eq!(messages, vec!["new warn", "old error"]);
        }
        other => panic!("unexpected reply {other:?}"),
    }

    match harness
        .query(Query::GetLogs { limit: None, level: None, contains: Some("old-req".to_owned()) })
        .await
    {
        QueryReply::Ok(QueryResult::Logs(list)) => {
            let messages: Vec<_> = list.lines.iter().map(|line| line.message.as_str()).collect();
            assert_eq!(messages, vec!["old error", "old info"]);
        }
        other => panic!("unexpected reply {other:?}"),
    }

    match harness.query(Query::GetLogs { limit: Some(2), level: None, contains: None }).await {
        QueryReply::Ok(QueryResult::Logs(list)) => assert_eq!(list.lines.len(), 2),
        other => panic!("unexpected reply {other:?}"),
    }

    for limit in [0, 1001] {
        match harness
            .query(Query::GetLogs { limit: Some(limit), level: None, contains: None })
            .await
        {
            QueryReply::Failed(error) => assert_eq!(error.code.as_str(), "app.query.limit"),
            other => panic!("unexpected reply {other:?}"),
        }
    }

    let empty = common::build_harness();
    match empty.query(Query::GetLogs { limit: None, level: None, contains: None }).await {
        QueryReply::Ok(QueryResult::Logs(list)) => assert!(list.lines.is_empty()),
        other => panic!("unexpected reply {other:?}"),
    }
}

fn seeded_upload_payload(operation: RequestId, file_id: NodeId, now: Timestamp) -> Vec<u8> {
    let plan = storage::PlacementPlan {
        stored_size: 4,
        parts: vec![storage::PartPlan {
            part_index: types::PartIndex(0),
            byte_offset: 0,
            byte_length: 4,
            account_id: types::AccountId::from_uuid(Uuid::from_u128(9)),
        }],
    };
    let mut journal = storage::UploadJournal::start(
        storage::OperationId::from_bytes(operation.wire_bytes()),
        file_id,
        &plan,
        now,
    );
    journal.state = storage::UploadState::Uploading;
    app::encode_storage_journal(&storage::JournalRecord::Upload(journal)).unwrap()
}

#[tokio::test]
async fn query_context_syncs_after_unlock() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let slot = CredentialSlot::vault_keys(vault_id);
    harness.credstore.delete(&slot).unwrap();
    let restarted = harness.restart(path, 0);
    drop(harness);

    match restarted.query(Query::GetSessionState).await {
        QueryReply::Ok(QueryResult::SessionState(state)) => {
            assert_eq!(state.state, SessionState::Locked);
        }
        other => panic!("unexpected reply {other:?}"),
    }

    let unlocked = restarted.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));

    match restarted.query(Query::GetSessionState).await {
        QueryReply::Ok(QueryResult::SessionState(state)) => {
            assert_eq!(state.state, SessionState::Unlocked);
        }
        other => panic!("unexpected reply {other:?}"),
    }
}

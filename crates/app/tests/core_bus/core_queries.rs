use super::*;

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

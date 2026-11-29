#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use unifs_credstore::CredStore;
mod common;

use unifs_protocol::{Query, QueryReply, QueryResult, SessionState, PROTOCOL_VERSION};

#[test]
fn builds_a_core_handle_with_the_frozen_protocol_version() {
    let harness = common::build_harness();
    assert_eq!(harness.app.protocol_version(), PROTOCOL_VERSION);
    assert_eq!(harness.handle.protocol_version(), PROTOCOL_VERSION);
    assert_eq!(unifs_protocol::PROTOCOL_VERSION.0, 1);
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
            assert_eq!(settings.encryption_default, unifs_types::EncryptionMode::Plain);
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

use unifs_protocol::{Command, CommandResult, SecretString, UnlockMethod};
use unifs_types::{EncryptionMode, ProviderId};

fn connect_command() -> Command {
    Command::ConnectAccount { provider: ProviderId::Gdrive, reconnect_account_id: None }
}

fn create_command() -> Command {
    Command::CreateVault {
        password: SecretString::new(common::PASSWORD),
        encryption_default: EncryptionMode::Plain,
    }
}

fn unlock_command(password: &str) -> Command {
    Command::UnlockVault { password: SecretString::new(password) }
}

#[tokio::test]
async fn account_connection_uses_the_auth_host_and_credential_store() {
    let harness = common::build_harness();
    let events = harness.submit_and_wait(connect_command()).await;
    match common::completed(&events) {
        CommandResult::AccountConnected { account } => {
            assert_eq!(account.provider, ProviderId::Gdrive);
            assert_eq!(account.status, unifs_types::AccountStatus::Active);
        }
        other => panic!("unexpected result {other:?}"),
    }
    assert!(harness.credstore.probe().is_ok());
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].status, unifs_types::AccountStatus::Active);
    assert_eq!(accounts[0].role, unifs_types::AccountRole::Secondary);
}

#[tokio::test]
async fn a_connected_account_is_pending_again_after_restart() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    let connected = harness.submit_and_wait(connect_command()).await;
    let account_id = match common::completed(&connected) {
        unifs_protocol::CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let before = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(before.len(), 1);

    let restarted = harness.restart(path, 1);
    let after = match restarted.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].account_id, account_id);
    match restarted.query(Query::GetSessionState).await {
        QueryReply::Ok(QueryResult::SessionState(report)) => {
            assert_eq!(report.state, SessionState::NoVault);
        }
        other => panic!("unexpected reply {other:?}"),
    }
    let created = restarted.submit_and_wait(create_command()).await;
    assert!(matches!(
        common::completed(&created),
        unifs_protocol::CommandResult::VaultCreated { .. }
    ));
}

#[tokio::test]
async fn restarting_before_vault_creation_keeps_master_selection_deterministic() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    for _ in 0..2 {
        let connected = harness.submit_and_wait(connect_command()).await;
        assert!(matches!(
            common::completed(&connected),
            unifs_protocol::CommandResult::AccountConnected { .. }
        ));
    }

    let restarted = harness.restart(path.clone(), 1);
    let created = restarted.submit_and_wait(create_command()).await;
    assert!(matches!(
        common::completed(&created),
        unifs_protocol::CommandResult::VaultCreated { .. }
    ));

    let accounts = match restarted.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let master = accounts
        .iter()
        .find(|account| account.role == unifs_types::AccountRole::Master)
        .expect("master account");
    let stored = unifs_db::Database::open(&path).unwrap().accounts().unwrap();
    assert_eq!(master.account_id, stored[0].account_id);
}

#[tokio::test]
async fn vault_creation_persists_the_vault_and_recovery_set() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    let events = harness.submit_and_wait(create_command()).await;
    match common::completed(&events) {
        CommandResult::VaultCreated { encryption_default, recovery_keys, .. } => {
            assert_eq!(*encryption_default, EncryptionMode::Plain);
            assert!(recovery_keys
                .as_ref()
                .is_some_and(|keys| { keys.keys().iter().all(|key| !key.is_empty()) }));
        }
        other => panic!("unexpected result {other:?}"),
    }
    match harness.query(Query::GetRecoveryStatus).await {
        QueryReply::Ok(QueryResult::RecoveryStatus(status)) => {
            assert_eq!(status.copies_total, 5);
            assert_eq!(status.copies_present, 5);
        }
        other => panic!("unexpected reply {other:?}"),
    }
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].role, unifs_types::AccountRole::Master);
}

#[tokio::test]
async fn a_second_vault_creation_is_rejected() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let events = harness.submit_and_wait(create_command()).await;
    let error = common::failed(&events);
    assert_eq!(error.code.as_str(), "app.vault.exists");
    assert_eq!(error.kind, unifs_types::ErrorKind::Conflict);
}

#[tokio::test]
async fn unlock_accepts_the_password_and_rejects_a_wrong_one() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let events = harness.submit_and_wait(unlock_command(common::PASSWORD)).await;
    match common::completed(&events) {
        CommandResult::VaultUnlocked { method, .. } => assert_eq!(*method, UnlockMethod::Password),
        other => panic!("unexpected result {other:?}"),
    }
    let events = harness.submit_and_wait(unlock_command("wrong password")).await;
    let error = common::failed(&events);
    assert_eq!(error.code.as_str(), "app.vault.invalid_password");
    assert_eq!(error.kind, unifs_types::ErrorKind::UserActionRequired);
}

#[tokio::test]
async fn a_used_recovery_key_cannot_open_the_vault_again() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let key = match common::completed(&created) {
        CommandResult::VaultCreated { recovery_keys, .. } => {
            recovery_keys.as_ref().expect("the initial recovery set").keys()[0]
                .expose_secret()
                .to_owned()
        }
        other => panic!("unexpected result {other:?}"),
    };
    let first = harness
        .submit_and_wait(Command::UnlockWithRecoveryKey {
            recovery_key: SecretString::new(key.clone()),
            new_password: SecretString::new(common::NEW_PASSWORD),
        })
        .await;
    assert!(matches!(common::completed(&first), CommandResult::VaultUnlocked { .. }));
    let confirmed = harness.submit_and_wait(Command::ConfirmRecoveryKeysSaved).await;
    assert!(matches!(common::completed(&confirmed), CommandResult::RecoveryKeysConfirmed));
    let second = harness
        .submit_and_wait(Command::UnlockWithRecoveryKey {
            recovery_key: SecretString::new(key),
            new_password: SecretString::new(common::NEW_PASSWORD),
        })
        .await;
    assert_eq!(common::failed(&second).code.as_str(), "app.recovery.copy_missing");
}

#[tokio::test]
async fn a_regenerated_set_invalidates_the_previous_recovery_keys() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let old_key = match common::completed(&created) {
        CommandResult::VaultCreated { recovery_keys, .. } => {
            recovery_keys.as_ref().expect("the initial recovery set").keys()[0]
                .expose_secret()
                .to_owned()
        }
        other => panic!("unexpected result {other:?}"),
    };
    let regenerated = harness
        .submit_and_wait(Command::RegenerateRecoveryKeys {
            password: SecretString::new(common::PASSWORD),
        })
        .await;
    assert!(matches!(
        common::completed(&regenerated),
        CommandResult::RecoveryKeysRegenerated { .. }
    ));
    let confirmed = harness.submit_and_wait(Command::ConfirmRecoveryKeysSaved).await;
    assert!(matches!(common::completed(&confirmed), CommandResult::RecoveryKeysConfirmed));
    let attempt = harness
        .submit_and_wait(Command::UnlockWithRecoveryKey {
            recovery_key: SecretString::new(old_key),
            new_password: SecretString::new(common::NEW_PASSWORD),
        })
        .await;
    assert_eq!(common::failed(&attempt).code.as_str(), "app.recovery.copy_missing");
}

#[tokio::test]
async fn a_failed_recovery_upload_keeps_the_old_set_usable() {
    use unifs_credstore::CredentialSlot;
    let harness = common::build_harness();
    let connected = harness.submit_and_wait(connect_command()).await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let created = harness.submit_and_wait(create_command()).await;
    let (vault_id, old_key) = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, recovery_keys, .. } => (
            *vault_id,
            recovery_keys.as_ref().expect("the initial set").keys()[0].expose_secret().to_owned(),
        ),
        other => panic!("unexpected result {other:?}"),
    };
    let slot = CredentialSlot::oauth_account(vault_id, account_id);
    let credentials = harness.credstore.load(&slot).unwrap().unwrap();
    harness
        .factory
        .arm_failure(credentials.as_bytes(), "begin_upload", "provider.object_name.invalid", None)
        .unwrap();
    let regenerated = harness
        .submit_and_wait(Command::RegenerateRecoveryKeys {
            password: SecretString::new(common::PASSWORD),
        })
        .await;
    assert_eq!(common::failed(&regenerated).code.as_str(), "provider.object_name.invalid");

    let confirmed = harness.submit_and_wait(Command::ConfirmRecoveryKeysSaved).await;
    assert_eq!(common::failed(&confirmed).code.as_str(), "app.operation.not_found");

    let unlocked = harness
        .submit_and_wait(Command::UnlockWithRecoveryKey {
            recovery_key: SecretString::new(old_key),
            new_password: SecretString::new(common::NEW_PASSWORD),
        })
        .await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
}

#[tokio::test]
async fn confirming_recovery_keys_without_a_pending_set_fails() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let events = harness.submit_and_wait(Command::ConfirmRecoveryKeysSaved).await;
    assert_eq!(common::failed(&events).code.as_str(), "app.operation.not_found");
}

#[tokio::test]
async fn password_change_replaces_the_envelope_wrap_only() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let events = harness
        .submit_and_wait(Command::ChangePassword {
            current_password: SecretString::new(common::PASSWORD),
            new_password: SecretString::new(common::NEW_PASSWORD),
        })
        .await;
    match common::completed(&events) {
        CommandResult::PasswordChanged { envelope_revision } => assert_eq!(envelope_revision.0, 2),
        other => panic!("unexpected result {other:?}"),
    }
    let old = harness.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert_eq!(common::failed(&old).code.as_str(), "app.vault.invalid_password");
    let new = harness.submit_and_wait(unlock_command(common::NEW_PASSWORD)).await;
    assert!(matches!(common::completed(&new), CommandResult::VaultUnlocked { .. }));
}

#[tokio::test]
async fn recovery_keys_are_returned_once_and_open_the_vault() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let events = harness
        .submit_and_wait(Command::RegenerateRecoveryKeys {
            password: SecretString::new(common::PASSWORD),
        })
        .await;
    let keys = match common::completed(&events) {
        CommandResult::RecoveryKeysRegenerated { keys } => keys.clone(),
        other => panic!("unexpected result {other:?}"),
    };
    assert!(!keys.keys()[0].expose_secret().is_empty());
    assert!(!format!("{keys:?}").contains(keys.keys()[0].expose_secret()));
    let confirmed = harness.submit_and_wait(Command::ConfirmRecoveryKeysSaved).await;
    assert!(matches!(common::completed(&confirmed), CommandResult::RecoveryKeysConfirmed));
    let recovery = keys.keys()[0].expose_secret().to_owned();
    let events = harness
        .submit_and_wait(Command::UnlockWithRecoveryKey {
            recovery_key: SecretString::new(recovery),
            new_password: SecretString::new(common::NEW_PASSWORD),
        })
        .await;
    match common::completed(&events) {
        CommandResult::VaultUnlocked { method, recovery_keys, .. } => {
            assert_eq!(*method, UnlockMethod::RecoveryKey);
            assert!(recovery_keys
                .as_ref()
                .is_some_and(|keys| { keys.keys().iter().all(|key| !key.is_empty()) }));
        }
        other => panic!("unexpected result {other:?}"),
    }
    match harness.query(Query::GetRecoveryStatus).await {
        QueryReply::Ok(QueryResult::RecoveryStatus(status)) => {
            assert_eq!(status.copies_present, 5);
        }
        other => panic!("unexpected reply {other:?}"),
    }
}

#[tokio::test]
async fn vault_key_rotation_advances_the_key_and_envelope_versions() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let events = harness
        .submit_and_wait(Command::RotateVaultKey { password: SecretString::new(common::PASSWORD) })
        .await;
    match common::completed(&events) {
        CommandResult::VaultKeyRotated { key_version, envelope_revision, recovery_keys } => {
            assert_eq!(key_version.0, 2);
            assert_eq!(envelope_revision.0, 3);
            assert!(recovery_keys
                .as_ref()
                .is_some_and(|keys| { keys.keys().iter().all(|key| !key.is_empty()) }));
        }
        other => panic!("unexpected result {other:?}"),
    }
    let second = harness
        .submit_and_wait(Command::RotateVaultKey { password: SecretString::new(common::PASSWORD) })
        .await;
    match common::completed(&second) {
        CommandResult::VaultKeyRotated { key_version, recovery_keys, .. } => {
            assert_eq!(key_version.0, 3);
            assert!(recovery_keys.is_some());
        }
        other => panic!("unexpected result {other:?}"),
    }
    let events = harness.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&events), CommandResult::VaultUnlocked { .. }));
}

use std::path::PathBuf;
use unifs_types::NodeId;
use uuid::Uuid;

fn root_id() -> NodeId {
    NodeId::from_uuid(Uuid::nil())
}

async fn ready_harness() -> common::Harness {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    harness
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
    harness.files.put("/in/pixel.png", include_bytes!("fixtures/pixel.png"));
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
    assert_eq!(uploaded[0].status, unifs_types::NodeStatus::Complete);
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

use unifs_credstore::CredentialSlot;
use unifs_crypto::{decode_keys_blob, KeyPurpose};
use unifs_protocol::{GlobalEvent, SyncState};
use unifs_provider_api::{
    CancelFlag, LocationKind, MimeType, ObjectName, PageRequest, ProviderFactory, QuotaState,
};
use unifs_types::{
    ChangeRecordHeader, DeviceId, KeyVersion, NodeKind, NodeRecord, NodeStatus, RequestId,
    Timestamp, VaultOp, VaultRevision,
};
use unifs_vault::ChangeRecordName;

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
    assert_eq!(error.kind, unifs_types::ErrorKind::QuotaExceeded);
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
            assert_eq!(stats.accounts.len(), 1);
            assert_eq!(stats.accounts[0].reserved_bytes, 0);
        }
        other => panic!("unexpected reply {other:?}"),
    }
    match harness.query(Query::GetOperations).await {
        QueryReply::Ok(QueryResult::Operations(list)) => {
            assert!(list.operations.iter().any(|operation| {
                operation.kind == unifs_protocol::OperationKind::UploadFiles
                    && operation.state == unifs_protocol::OperationState::Completed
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
    let mut rng = unifs_testkit::build_fixed_rng(7);
    let bytes = unifs_vault::encode_change_record(
        &name,
        &record,
        key,
        KeyVersion(1),
        &unifs_vault::EncodeOptions::new(1_048_576, 3),
        &mut rng,
    )
    .unwrap();
    let object_name = ObjectName::from_bytes(name.to_string().as_bytes()).unwrap();
    let mime = MimeType::from_bytes(b"application/octet-stream").unwrap();
    unifs_sync::upload_object(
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

fn reconnect_command(account_id: unifs_types::AccountId) -> Command {
    Command::ConnectAccount { provider: ProviderId::Gdrive, reconnect_account_id: Some(account_id) }
}

#[tokio::test]
async fn disconnect_and_reconnect_preserve_vault_records() {
    let harness = common::build_harness();
    let first = harness.submit_and_wait(connect_command()).await;
    let account_id = match common::completed(&first) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.submit_and_wait(create_command()).await;
    let events = harness.submit_and_wait(Command::DisconnectAccount { account_id }).await;
    assert!(matches!(common::completed(&events), CommandResult::AccountDisconnected { .. }));
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(accounts[0].account_id, account_id);
    assert_eq!(accounts[0].status, unifs_types::AccountStatus::Disconnected);
    let events = harness.submit_and_wait(reconnect_command(account_id)).await;
    match common::completed(&events) {
        CommandResult::AccountConnected { account } => {
            assert_eq!(account.account_id, account_id);
            assert_eq!(account.status, unifs_types::AccountStatus::Active);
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
        unifs_app::UnifsAppBuilder::new().with_bus_capacity(0, 1, 1).build().err().unwrap().code(),
        "app.config.bus"
    );
    assert_eq!(
        unifs_app::UnifsAppBuilder::new()
            .with_gdrive(unifs_provider_gdrive::GDriveConfig::new("", ""))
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
    assert_eq!(cancelled_state, Some(unifs_protocol::OperationState::Cancelled));
}

#[tokio::test]
async fn interrupted_delete_resumes_after_database_restart() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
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
    assert_eq!(common::failed(&failed).kind, unifs_types::ErrorKind::Transient);
    let restarted = harness.restart(path.clone(), 0);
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
    let database = unifs_db::Database::open(&path).unwrap();
    let journals = database.journal_entries(Some(unifs_db::JournalKind::Delete)).unwrap();
    assert!(journals.iter().all(|entry| entry.state == unifs_db::JournalState::Applied));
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
    let operation = unifs_storage::OperationId::from_bytes([31u8; 16]);
    let request_id = RequestId::from_uuid(Uuid::from_bytes(*operation.as_bytes()));
    let now = Timestamp { unix_ms: common::START_MS + 10 };
    let part_id;
    let part_account;
    {
        let mut database = unifs_db::Database::open(&path).unwrap();
        let parts = database.parts(file).unwrap();
        let part = parts[0].clone();
        part_id = part.provider_object_id.clone();
        part_account = part.account_id;
        let plan = unifs_storage::PlacementPlan {
            stored_size: part.byte_length,
            parts: vec![unifs_storage::PartPlan {
                part_index: part.part_index,
                byte_offset: part.byte_offset,
                byte_length: part.byte_length,
                account_id: part.account_id,
            }],
        };
        let mut journal =
            unifs_storage::UploadJournal::start(operation, interrupted_file, &plan, now);
        journal.state = unifs_storage::UploadState::Uploading;
        journal.parts[0].provider_object_id = Some(part.provider_object_id.clone());
        journal.parts[0].confirmed_offset = part.byte_length;
        journal.parts[0].provider_hash = part.provider_hash.clone();
        journal.parts[0].app_hash = part.app_hash.clone();
        journal.parts[0].provider_modified_at = Some(part.provider_modified_at.clone());
        journal.parts[0].status = unifs_types::PartStatus::Verified;
        let record = unifs_storage::JournalRecord::Upload(journal);
        let payload = unifs_app::encode_storage_journal(&record).unwrap();
        database.append_journal(request_id, unifs_db::JournalKind::Upload, &payload, now).unwrap();
        database.reserve(request_id, part.account_id, part.byte_length).unwrap();
    }
    let unlocked = restarted.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    let report = restarted.app.recover_interrupted().await.unwrap();
    assert_eq!(report.uploads_rolled_back, 1);
    let again = restarted.app.recover_interrupted().await.unwrap();
    assert_eq!(again.uploads_rolled_back, 0);
    let database = unifs_db::Database::open(&path).unwrap();
    assert!(database.reservations().unwrap().is_empty());
    let entry = database.journal_entry(request_id).unwrap().unwrap();
    assert_eq!(entry.state, unifs_db::JournalState::Applied);
    drop(database);
    let credentials = restarted
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, part_account))
        .unwrap()
        .unwrap();
    let provider = restarted.factory.restore(credentials.as_bytes()).unwrap();
    provider.stat(&part_id).await.expect("a committed part must survive the rollback");
}

async fn vault_change_record_count(
    harness: &common::Harness,
    vault_id: unifs_types::VaultId,
) -> usize {
    let credentials = master_credentials(harness, vault_id).await;
    let provider = harness.factory.restore(credentials.as_bytes()).expect("provider restore");
    let vault = provider.ensure_location(LocationKind::Vault).await.expect("vault location");
    let mut count = 0;
    let mut token = None;
    loop {
        let page = provider
            .list_page(
                &vault,
                &PageRequest { page_size: 1000, page_token: token.clone() },
                &CancelFlag::new(),
            )
            .await
            .expect("vault listing");
        count += page
            .items
            .iter()
            .filter(|object| {
                std::str::from_utf8(&object.name).is_ok_and(|name| name.starts_with("change-"))
            })
            .count();
        token = page.next_token;
        if token.is_none() {
            break;
        }
    }
    count
}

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
    assert!(matches!(common::terminal(&failed), unifs_protocol::RequestEvent::Failed(_)));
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
    assert!(matches!(common::terminal(&failed), unifs_protocol::RequestEvent::Failed(_)));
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

async fn master_credentials(
    harness: &common::Harness,
    vault_id: unifs_types::VaultId,
) -> unifs_credstore::SecretBytes {
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    harness
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, accounts[0].account_id))
        .expect("credential store load")
        .expect("oauth credentials present")
}

async fn newest_envelope_versions(
    harness: &common::Harness,
    vault_id: unifs_types::VaultId,
) -> Vec<u32> {
    let credentials = master_credentials(harness, vault_id).await;
    let provider = harness.factory.restore(credentials.as_bytes()).expect("provider restore");
    let vault = provider.ensure_location(LocationKind::Vault).await.expect("vault location");
    let mut objects = Vec::new();
    let mut token = None;
    loop {
        let page = provider
            .list_page(
                &vault,
                &PageRequest { page_size: 1000, page_token: token.clone() },
                &CancelFlag::new(),
            )
            .await
            .expect("vault listing");
        objects.extend(page.items);
        token = page.next_token;
        if token.is_none() {
            break;
        }
    }
    let mut newest: Option<(u64, Vec<u8>)> = None;
    for object in objects {
        let Ok(text) = std::str::from_utf8(&object.name) else {
            continue;
        };
        let Ok(name) = unifs_vault::EnvelopeObjectName::parse(text) else {
            continue;
        };
        let revision = name.revision().0;
        if newest.as_ref().is_none_or(|(best, _)| revision > *best) {
            let id = unifs_types::ProviderObjectId::parse_bytes(&object.provider_object_id)
                .expect("envelope identifier");
            let mut body = provider.open_download(&id, None).await.expect("envelope download");
            let mut bytes = Vec::new();
            loop {
                let chunk = body
                    .read_chunk(8 * 1024 * 1024, &CancelFlag::new())
                    .await
                    .expect("envelope chunk");
                if chunk.is_empty() {
                    break;
                }
                bytes.extend_from_slice(&chunk);
            }
            newest = Some((revision, bytes));
        }
    }
    let (_, bytes) = newest.expect("envelope present");
    let config = common::test_config();
    let opened = unifs_crypto::open_envelope(
        common::PASSWORD.as_bytes(),
        &bytes,
        &unifs_crypto::Argon2Limits::from_config(&config),
    )
    .expect("envelope open");
    let mut versions: Vec<u32> =
        opened.into_keys().vault_keys().iter().map(|entry| entry.version().0).collect();
    versions.sort_unstable();
    versions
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
    let operation = unifs_storage::OperationId::from_bytes([32u8; 16]);
    let request_id = RequestId::from_uuid(Uuid::from_bytes(*operation.as_bytes()));
    let now = Timestamp { unix_ms: common::START_MS + 11 };
    let account_id = {
        let mut database = unifs_db::Database::open(&path).unwrap();
        let parts = database.parts(file).unwrap();
        let part = parts[0].clone();
        let plan = unifs_storage::PlacementPlan {
            stored_size: part.byte_length,
            parts: vec![unifs_storage::PartPlan {
                part_index: part.part_index,
                byte_offset: part.byte_offset,
                byte_length: part.byte_length,
                account_id: part.account_id,
            }],
        };
        let mut journal =
            unifs_storage::UploadJournal::start(operation, interrupted_file, &plan, now);
        journal.state = unifs_storage::UploadState::Uploading;
        journal.parts[0].provider_object_id =
            Some(unifs_types::ProviderObjectId::parse_bytes(b"orphan-part").unwrap());
        journal.parts[0].confirmed_offset = part.byte_length;
        journal.parts[0].provider_hash = part.provider_hash.clone();
        journal.parts[0].app_hash = part.app_hash.clone();
        journal.parts[0].provider_modified_at = Some(part.provider_modified_at.clone());
        journal.parts[0].status = unifs_types::PartStatus::Verified;
        let record = unifs_storage::JournalRecord::Upload(journal);
        let payload = unifs_app::encode_storage_journal(&record).unwrap();
        database.append_journal(request_id, unifs_db::JournalKind::Upload, &payload, now).unwrap();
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
        .arm_failure(credentials.as_bytes(), "delete_object", "provider.transient", None)
        .unwrap();
    let unlocked = restarted.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    assert!(restarted.app.recover_interrupted().await.is_err());
    let database = unifs_db::Database::open(&path).unwrap();
    let entry = database.journal_entry(request_id).unwrap().unwrap();
    assert_eq!(entry.state, unifs_db::JournalState::Pending);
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
        let mut database = unifs_db::Database::open(&path).unwrap();
        let part = database.parts(file).unwrap()[0].clone();
        database
            .append_journal(request_id, unifs_db::JournalKind::Upload, b"not a journal", now)
            .unwrap();
        database.reserve(request_id, part.account_id, 10).unwrap();
    }
    let unlocked = restarted.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    restarted.app.recover_interrupted().await.unwrap();
    let database = unifs_db::Database::open(&path).unwrap();
    assert_eq!(
        database.journal_entry(request_id).unwrap().unwrap().state,
        unifs_db::JournalState::Failed
    );
    assert!(database
        .reservations()
        .unwrap()
        .iter()
        .all(|reservation| reservation.transaction_id != request_id));
}

#[tokio::test]
async fn an_undecodable_applied_journal_fails_recovery() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let request_id = RequestId::from_uuid(Uuid::new_v4());
    let now = Timestamp { unix_ms: common::START_MS + 13 };
    {
        let mut database = unifs_db::Database::open(&path).unwrap();
        database
            .append_journal(request_id, unifs_db::JournalKind::Upload, b"not a journal", now)
            .unwrap();
        database.mark_journal_applied(request_id, now).unwrap();
    }
    let restarted = harness.restart(path.clone(), 0);
    drop(harness);
    let error = restarted.app.recover_interrupted().await.expect_err("recovery fails");
    assert_eq!(error.code(), "storage.journal.store");
    let database = unifs_db::Database::open(&path).unwrap();
    assert_eq!(
        database.journal_entry(request_id).unwrap().unwrap().state,
        unifs_db::JournalState::Applied
    );
}

#[allow(clippy::too_many_arguments)]
fn inject_upload_journal(
    path: &std::path::Path,
    operation: unifs_storage::OperationId,
    request_id: RequestId,
    file_id: NodeId,
    part: &unifs_types::PartRecord,
    state: unifs_storage::UploadState,
    record: Option<&str>,
    now: Timestamp,
) -> unifs_types::AccountId {
    let mut database = unifs_db::Database::open(path).unwrap();
    let plan = unifs_storage::PlacementPlan {
        stored_size: part.byte_length,
        parts: vec![unifs_storage::PartPlan {
            part_index: part.part_index,
            byte_offset: part.byte_offset,
            byte_length: part.byte_length,
            account_id: part.account_id,
        }],
    };
    let mut journal = unifs_storage::UploadJournal::start(operation, file_id, &plan, now);
    journal.state = state;
    journal.vault_commit_record = record.map(str::to_owned);
    journal.parts[0].provider_object_id = Some(part.provider_object_id.clone());
    journal.parts[0].confirmed_offset = part.byte_length;
    journal.parts[0].provider_hash = part.provider_hash.clone();
    journal.parts[0].app_hash = part.app_hash.clone();
    journal.parts[0].provider_modified_at = Some(part.provider_modified_at.clone());
    journal.parts[0].status = unifs_types::PartStatus::Verified;
    let record = unifs_storage::JournalRecord::Upload(journal);
    let payload = unifs_app::encode_storage_journal(&record).unwrap();
    database.append_journal(request_id, unifs_db::JournalKind::Upload, &payload, now).unwrap();
    database.reserve(request_id, part.account_id, part.byte_length).unwrap();
    part.account_id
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
    let part = unifs_db::Database::open(&path).unwrap().parts(file).unwrap()[0].clone();
    let restarted = harness.restart(path.clone(), 1);
    drop(harness);
    let operation = unifs_storage::OperationId::from_bytes([41u8; 16]);
    let request_id = RequestId::from_uuid(Uuid::from_bytes(*operation.as_bytes()));
    let now = Timestamp { unix_ms: common::START_MS + 21 };
    inject_upload_journal(
        &path,
        operation,
        request_id,
        NodeId::from_uuid(Uuid::new_v4()),
        &part,
        unifs_storage::UploadState::VaultCommitInFlight,
        Some("change-00000000000000000099-deadbeef"),
        now,
    );
    let unlocked = restarted.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    let report = restarted.app.recover_interrupted().await.unwrap();
    assert_eq!(report.uploads_rolled_back, 1);
    let database = unifs_db::Database::open(&path).unwrap();
    assert_eq!(
        database.journal_entry(request_id).unwrap().unwrap().state,
        unifs_db::JournalState::Applied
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
    let part = unifs_db::Database::open(&path).unwrap().parts(file).unwrap()[0].clone();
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
    let operation = unifs_storage::OperationId::from_bytes([42u8; 16]);
    let request_id = RequestId::from_uuid(Uuid::from_bytes(*operation.as_bytes()));
    let now = Timestamp { unix_ms: common::START_MS + 22 };
    inject_upload_journal(
        &path,
        operation,
        request_id,
        file,
        &part,
        unifs_storage::UploadState::VaultCommitInFlight,
        Some(&record_name),
        now,
    );
    let unlocked = restarted.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    let report = restarted.app.recover_interrupted().await.unwrap();
    assert_eq!(report.uploads_rolled_back, 0);
    let database = unifs_db::Database::open(&path).unwrap();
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
    let payload = unifs_app::encode_key_journal_payload("started", &[]).unwrap();
    let now = Timestamp { unix_ms: common::START_MS + 20 };
    {
        let mut database = unifs_db::Database::open(&path).unwrap();
        database
            .append_journal(request_id, unifs_db::JournalKind::VaultKeyRotation, &payload, now)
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
    let database = unifs_db::Database::open(&path).unwrap();
    let entry = database.journal_entry(request_id).unwrap().unwrap();
    assert_eq!(entry.state, unifs_db::JournalState::Applied);
}

async fn three_account_setup(
    harness: &common::Harness,
    path: &std::path::Path,
) -> (unifs_types::VaultId, Vec<unifs_types::AccountId>) {
    let mut ids = Vec::new();
    for _ in 0..3 {
        let events = harness.submit_and_wait(connect_command()).await;
        match common::completed(&events) {
            CommandResult::AccountConnected { account } => ids.push(account.account_id),
            other => panic!("unexpected result {other:?}"),
        }
    }
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let _ = path;
    (vault_id, ids)
}

#[tokio::test]
async fn removing_a_secondary_migrates_its_parts_and_deletes_the_old_objects() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    let (vault_id, ids) = three_account_setup(&harness, &path).await;
    let master_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[0])).unwrap().unwrap();
    let secondary_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[1])).unwrap().unwrap();
    harness
        .factory
        .set_quota(
            master_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 10_000, used_bytes: 0 },
        )
        .unwrap();
    harness
        .factory
        .set_quota(
            secondary_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 50, used_bytes: 0 },
        )
        .unwrap();
    harness.files.put("/in/migrate.txt", b"migrate this small file");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/migrate.txt")],
            encryption: None,
        })
        .await;
    let file = match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    {
        let database = unifs_db::Database::open(&path).unwrap();
        let parts = database.parts(file).unwrap();
        assert_eq!(parts[0].account_id, ids[1]);
    }
    let removed = harness.submit_and_wait(Command::RemoveAccount { account_id: ids[1] }).await;
    assert!(matches!(common::completed(&removed), CommandResult::AccountRemoved { .. }));
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(accounts.len(), 2);
    let again = harness.submit_and_wait(Command::RemoveAccount { account_id: ids[1] }).await;
    assert_eq!(common::failed(&again).code.as_str(), "app.account.not_found");
    let download = harness
        .submit_and_wait(Command::DownloadFile {
            file_id: file,
            destination: PathBuf::from("/out/migrate.txt"),
        })
        .await;
    assert!(matches!(common::completed(&download), CommandResult::DownloadCompleted { .. }));
    assert_eq!(
        harness.files.get("/out/migrate.txt").as_deref(),
        Some(b"migrate this small file".as_slice())
    );
    {
        let database = unifs_db::Database::open(&path).unwrap();
        let parts = database.parts(file).unwrap();
        assert!(parts.iter().all(|part| part.account_id != ids[1]));
    }
}

#[tokio::test]
async fn removing_a_secondary_refuses_to_migrate_a_corrupted_part() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    let (vault_id, ids) = three_account_setup(&harness, &path).await;
    let master_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[0])).unwrap().unwrap();
    let secondary_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[1])).unwrap().unwrap();
    harness
        .factory
        .set_quota(
            master_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 10_000, used_bytes: 0 },
        )
        .unwrap();
    harness
        .factory
        .set_quota(
            secondary_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 50, used_bytes: 0 },
        )
        .unwrap();
    harness.files.put("/in/corrupt.txt", b"corrupt this file before migration");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/corrupt.txt")],
            encryption: None,
        })
        .await;
    let file = match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    let object_id = {
        let database = unifs_db::Database::open(&path).unwrap();
        let parts = database.parts(file).unwrap();
        assert_eq!(parts[0].account_id, ids[1]);
        parts[0].provider_object_id.clone()
    };
    harness
        .factory
        .modify_object(
            secondary_credentials.as_bytes(),
            &object_id,
            b"corrupt this file BEFORE migration",
        )
        .unwrap();

    let removed = harness.submit_and_wait(Command::RemoveAccount { account_id: ids[1] }).await;
    assert_eq!(common::failed(&removed).kind, unifs_types::ErrorKind::Integrity);
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(accounts.len(), 3);
}

#[tokio::test]
async fn removing_a_secondary_reports_insufficient_space_without_touching_it() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    let (vault_id, ids) = three_account_setup(&harness, &path).await;
    let secondary_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[1])).unwrap().unwrap();
    harness
        .factory
        .set_quota(
            secondary_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 50, used_bytes: 0 },
        )
        .unwrap();
    harness.files.put("/in/stuck.txt", b"stuck on the secondary");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/stuck.txt")],
            encryption: None,
        })
        .await;
    assert!(matches!(common::completed(&upload), CommandResult::UploadCompleted { .. }));
    for (index, total) in [(0usize, 1u64), (2usize, 1u64)] {
        let credentials = harness
            .credstore
            .load(&CredentialSlot::oauth_account(vault_id, ids[index]))
            .unwrap()
            .unwrap();
        harness
            .factory
            .set_quota(
                credentials.as_bytes(),
                QuotaState::Finite { total_bytes: total, used_bytes: 0 },
            )
            .unwrap();
    }
    let removed = harness.submit_and_wait(Command::RemoveAccount { account_id: ids[1] }).await;
    let error = common::failed(&removed);
    assert_eq!(error.code.as_str(), "storage.placement.insufficient_space");
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(accounts.len(), 3);
}

#[tokio::test]
async fn removing_the_master_moves_the_vault_and_roles_to_the_next_account() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    let (vault_id, ids) = three_account_setup(&harness, &path).await;
    let master_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[0])).unwrap().unwrap();
    let secondary_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[1])).unwrap().unwrap();
    harness
        .factory
        .set_quota(
            master_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 10_000, used_bytes: 0 },
        )
        .unwrap();
    harness
        .factory
        .set_quota(
            secondary_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 50, used_bytes: 0 },
        )
        .unwrap();
    harness.files.put("/in/master-move.txt", b"survives the master move");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/master-move.txt")],
            encryption: None,
        })
        .await;
    let file = match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness
        .factory
        .set_quota(
            secondary_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .unwrap();
    let removed = harness.submit_and_wait(Command::RemoveAccount { account_id: ids[0] }).await;
    assert!(matches!(common::completed(&removed), CommandResult::AccountRemoved { .. }));
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(accounts.len(), 2);
    let master =
        accounts.iter().find(|account| account.role == unifs_types::AccountRole::Master).unwrap();
    assert_eq!(master.account_id, ids[1]);
    let again = harness.submit_and_wait(Command::RemoveAccount { account_id: ids[0] }).await;
    assert_eq!(common::failed(&again).code.as_str(), "app.account.not_found");
    let unlocked = harness.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    let download = harness
        .submit_and_wait(Command::DownloadFile {
            file_id: file,
            destination: PathBuf::from("/out/master-move.txt"),
        })
        .await;
    assert!(matches!(common::completed(&download), CommandResult::DownloadCompleted { .. }));
    assert_eq!(
        harness.files.get("/out/master-move.txt").as_deref(),
        Some(b"survives the master move".as_slice())
    );
}

#[tokio::test]
async fn removing_the_only_master_reports_master_move_unavailable() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let _ = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let removed = harness
        .submit_and_wait(Command::RemoveAccount { account_id: accounts[0].account_id })
        .await;
    assert_eq!(common::failed(&removed).code.as_str(), "app.account.master_move_unavailable");
}

use unifs_support::{build_config, ConfigValue};

#[tokio::test]
async fn the_backup_account_receives_vault_and_recovery_objects() {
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
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(
        accounts.iter().find(|account| account.account_id == backup).unwrap().role,
        unifs_types::AccountRole::Backup
    );
    let master_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, master)).unwrap().unwrap();
    let backup_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, backup)).unwrap().unwrap();
    let master_provider = harness.factory.restore(master_credentials.as_bytes()).unwrap();
    let backup_provider = harness.factory.restore(backup_credentials.as_bytes()).unwrap();
    let master_vault = master_provider.ensure_location(LocationKind::Vault).await.unwrap();
    let backup_vault = backup_provider.ensure_location(LocationKind::Vault).await.unwrap();
    let master_recovery = master_provider.ensure_location(LocationKind::Recovery).await.unwrap();
    let backup_recovery = backup_provider.ensure_location(LocationKind::Recovery).await.unwrap();
    let request = unifs_provider_api::PageRequest { page_size: 1000, page_token: None };
    let cancel = CancelFlag::new();
    let master_objects = master_provider.list_page(&master_vault, &request, &cancel).await.unwrap();
    let backup_objects = backup_provider.list_page(&backup_vault, &request, &cancel).await.unwrap();
    assert_eq!(master_objects.items.len(), backup_objects.items.len());
    let master_copies =
        master_provider.list_page(&master_recovery, &request, &cancel).await.unwrap();
    let backup_copies =
        backup_provider.list_page(&backup_recovery, &request, &cancel).await.unwrap();
    assert_eq!(master_copies.items.len(), 5);
    assert_eq!(backup_copies.items.len(), 5);
}

#[tokio::test]
async fn compaction_folds_the_change_log_after_the_record_trigger() {
    let config = build_config([
        ("sync.poll_interval", ConfigValue::U64(20)),
        ("transport.max_retries", ConfigValue::U32(1)),
        ("transport.piece_size", ConfigValue::U32(1)),
        ("placement.headroom", ConfigValue::U64(0)),
        ("argon2.memory_kib", ConfigValue::U32(19_456)),
        ("argon2.iterations", ConfigValue::U32(2)),
        ("argon2.parallelism", ConfigValue::U32(1)),
        ("compaction.max_records", ConfigValue::U32(1)),
        ("compaction.max_age", ConfigValue::U64(86_400_000)),
        ("compaction.keep_snapshots", ConfigValue::U32(3)),
    ])
    .unwrap();
    let harness = common::build_harness_with_config(config);
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.files.put("/in/compaction.txt", b"compact me");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/compaction.txt")],
            encryption: None,
        })
        .await;
    assert!(matches!(common::completed(&upload), CommandResult::UploadCompleted { .. }));
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let credentials = harness
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, accounts[0].account_id))
        .unwrap()
        .unwrap();
    let provider = harness.factory.restore(credentials.as_bytes()).unwrap();
    let vault = provider.ensure_location(LocationKind::Vault).await.unwrap();
    let request = unifs_provider_api::PageRequest { page_size: 1000, page_token: None };
    let objects = provider.list_page(&vault, &request, &CancelFlag::new()).await.unwrap();
    let changes = objects
        .items
        .iter()
        .filter(|object| {
            std::str::from_utf8(&object.name)
                .map(|name| name.starts_with("change-"))
                .unwrap_or(false)
        })
        .count();
    let snapshots = objects
        .items
        .iter()
        .filter(|object| {
            std::str::from_utf8(&object.name)
                .map(|name| name.starts_with("snapshot-"))
                .unwrap_or(false)
        })
        .count();
    assert_eq!(changes, 0);
    assert!(snapshots >= 1);
}

#[tokio::test]
async fn a_failed_backup_mirror_sets_the_behind_status_without_failing_the_commit() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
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
    let credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, backup)).unwrap().unwrap();
    harness
        .factory
        .set_quota(credentials.as_bytes(), QuotaState::Finite { total_bytes: 1, used_bytes: 0 })
        .unwrap();
    harness.files.put("/in/backup-behind.txt", b"master keeps working");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/backup-behind.txt")],
            encryption: None,
        })
        .await;
    assert!(matches!(common::completed(&upload), CommandResult::UploadCompleted { .. }));
    assert!(harness.app.backup_behind().await);
}

#[tokio::test]
async fn a_stale_recovery_copy_is_refused_before_the_envelope_changes() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let (vault_id, old_keys) = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, recovery_keys, .. } => {
            (*vault_id, recovery_keys.clone().unwrap())
        }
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
    let provider = harness.factory.restore(credentials.as_bytes()).unwrap();
    let recovery_location = provider.ensure_location(LocationKind::Recovery).await.unwrap();
    let old_key_text = old_keys.keys()[0].expose_secret().to_owned();
    let old_key = unifs_crypto::RecoveryKey::parse(&old_key_text).unwrap();
    let lookup = unifs_crypto::derive_recovery_lookup(&old_key).unwrap();
    let old_name =
        unifs_provider_api::ObjectName::from_bytes(lookup.to_lower_hex().as_bytes()).unwrap();
    let old_objects = provider.find_by_name(&recovery_location, &old_name).await.unwrap();
    let old_object = old_objects[0].clone();
    let mut body = provider
        .open_download(
            &unifs_types::ProviderObjectId::parse_bytes(&old_object.provider_object_id).unwrap(),
            None,
        )
        .await
        .unwrap();
    let mut old_copy = Vec::new();
    loop {
        let chunk = body.read_chunk(8 * 1024 * 1024, &CancelFlag::new()).await.unwrap();
        if chunk.is_empty() {
            break;
        }
        old_copy.extend_from_slice(&chunk);
    }
    let rotated = harness
        .submit_and_wait(Command::RotateVaultKey { password: SecretString::new(common::PASSWORD) })
        .await;
    let rotated_revision = match common::completed(&rotated) {
        CommandResult::VaultKeyRotated { envelope_revision, .. } => *envelope_revision,
        other => panic!("unexpected result {other:?}"),
    };
    unifs_sync::upload_object(
        &*provider,
        &recovery_location,
        &old_name,
        &old_copy,
        &unifs_provider_api::MimeType::from_bytes(b"application/octet-stream").unwrap(),
        &CancelFlag::new(),
    )
    .await
    .unwrap();
    let stale = harness
        .submit_and_wait(Command::UnlockWithRecoveryKey {
            recovery_key: SecretString::new(old_key_text),
            new_password: SecretString::new(common::NEW_PASSWORD),
        })
        .await;
    assert_eq!(common::failed(&stale).code.as_str(), "app.recovery.copy_stale");
    let unlocked = harness.submit_and_wait(unlock_command(common::PASSWORD)).await;
    match common::completed(&unlocked) {
        CommandResult::VaultUnlocked { envelope_revision, .. } => {
            assert_eq!(*envelope_revision, rotated_revision);
        }
        other => panic!("unexpected result {other:?}"),
    }
}

#[tokio::test]
async fn rotation_deletes_the_old_snapshot_with_the_same_name() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness
        .submit_and_wait(Command::RotateVaultKey { password: SecretString::new(common::PASSWORD) })
        .await;
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let credentials = harness
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, accounts[0].account_id))
        .unwrap()
        .unwrap();
    let provider = harness.factory.restore(credentials.as_bytes()).unwrap();
    let vault = provider.ensure_location(LocationKind::Vault).await.unwrap();
    let page = provider
        .list_page(
            &vault,
            &unifs_provider_api::PageRequest { page_size: 1000, page_token: None },
            &CancelFlag::new(),
        )
        .await
        .unwrap();
    let snapshots = page
        .items
        .iter()
        .filter(|object| {
            std::str::from_utf8(&object.name)
                .map(|name| name.starts_with("snapshot-"))
                .unwrap_or(false)
        })
        .count();
    assert_eq!(snapshots, 1);
}

#[tokio::test]
async fn a_pending_password_change_resumes_from_its_persisted_journal() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let request_id = RequestId::from_uuid(Uuid::new_v4());
    let payload = unifs_app::encode_key_journal_payload("started", &[]).unwrap();
    let now = Timestamp { unix_ms: common::START_MS + 30 };
    {
        let mut database = unifs_db::Database::open(&path).unwrap();
        database
            .append_journal(request_id, unifs_db::JournalKind::PasswordChange, &payload, now)
            .unwrap();
    }
    let result = harness
        .app
        .resume_password_change(
            &SecretString::new(common::PASSWORD),
            &SecretString::new(common::NEW_PASSWORD),
        )
        .await
        .unwrap();
    assert!(matches!(result, CommandResult::PasswordChanged { .. }));
    let unlocked = harness.submit_and_wait(unlock_command(common::NEW_PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    let database = unifs_db::Database::open(&path).unwrap();
    let entry = database.journal_entry(request_id).unwrap().unwrap();
    assert_eq!(entry.state, unifs_db::JournalState::Applied);
}

struct NoVideoDecoder;

impl unifs_app::VideoFrameDecoder for NoVideoDecoder {
    fn decode_frame(
        &self,
        _bytes: &[u8],
    ) -> Result<Option<unifs_app::DecodedVideoFrame>, unifs_app::AppError> {
        Ok(None)
    }
}

#[test]
fn builder_accepts_an_injected_video_decoder() {
    let harness = common::build_harness_with_decoder(std::sync::Arc::new(NoVideoDecoder));
    assert_eq!(harness.app.protocol_version().0, 1);
}

#[tokio::test]
async fn recovery_helpers_handle_empty_and_absent_state() {
    let harness = ready_harness().await;
    let report = harness.app.recover_interrupted().await.unwrap();
    assert_eq!(report, unifs_app::RecoveryReport::default());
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
    let recovery = unifs_crypto::RecoveryKey::parse(keys.keys()[0].expose_secret()).unwrap();
    let lookup = unifs_crypto::derive_recovery_lookup(&recovery).unwrap().to_lower_hex();
    let request_id = RequestId::from_uuid(Uuid::new_v4());
    let payload = unifs_app::encode_key_journal_payload("user_confirmed", &[lookup]).unwrap();
    let now = Timestamp { unix_ms: common::START_MS + 40 };
    {
        let mut database = unifs_db::Database::open(&path).unwrap();
        database
            .append_journal(
                request_id,
                unifs_db::JournalKind::RecoverySetReplacement,
                &payload,
                now,
            )
            .unwrap();
    }
    harness.app.rollback_recovery_replacement().await.unwrap();
    let database = unifs_db::Database::open(&path).unwrap();
    let entry = database.journal_entry(request_id).unwrap().unwrap();
    assert_eq!(entry.state, unifs_db::JournalState::Failed);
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
        let envelope = unifs_protocol::CommandEnvelope::new(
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
        matches!(rejected, Some(unifs_protocol::ProtocolError::CommandBusFull)),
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

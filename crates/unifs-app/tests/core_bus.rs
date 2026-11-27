#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use unifs_credstore::CredStore;
mod common;

use unifs_protocol::{Query, QueryReply, QueryResult, PROTOCOL_VERSION};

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
    assert_eq!(accounts.len(), 0);
}

#[tokio::test]
async fn vault_creation_persists_the_vault_and_recovery_set() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    let events = harness.submit_and_wait(create_command()).await;
    match common::completed(&events) {
        CommandResult::VaultCreated { encryption_default, .. } => {
            assert_eq!(*encryption_default, EncryptionMode::Plain);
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
    let recovery = keys.keys()[0].expose_secret().to_owned();
    let events = harness
        .submit_and_wait(Command::UnlockWithRecoveryKey {
            recovery_key: SecretString::new(recovery),
            new_password: SecretString::new(common::NEW_PASSWORD),
        })
        .await;
    match common::completed(&events) {
        CommandResult::VaultUnlocked { method, .. } => {
            assert_eq!(*method, UnlockMethod::RecoveryKey);
        }
        other => panic!("unexpected result {other:?}"),
    }
    match harness.query(Query::GetRecoveryStatus).await {
        QueryReply::Ok(QueryResult::RecoveryStatus(status)) => {
            assert_eq!(status.copies_present, 0);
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
        CommandResult::VaultKeyRotated { key_version, envelope_revision } => {
            assert_eq!(key_version.0, 2);
            assert_eq!(envelope_revision.0, 3);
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
use unifs_provider_api::{CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory};
use unifs_types::{
    ChangeRecordHeader, DeviceId, KeyVersion, NodeKind, NodeRecord, NodeStatus, Timestamp, VaultOp,
    VaultRevision,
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
async fn master_accounts_are_protected_and_unused_accounts_can_be_removed() {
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
    let events = harness.submit_and_wait(Command::RemoveAccount { account_id: master }).await;
    assert_eq!(common::failed(&events).code.as_str(), "app.account.master_protected");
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
    assert_eq!(
        unifs_app::UnifsAppBuilder::new().build().err().unwrap().code(),
        "app.config.provider"
    );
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

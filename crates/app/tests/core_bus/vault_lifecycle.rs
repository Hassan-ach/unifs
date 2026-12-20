use super::*;

#[tokio::test]
async fn account_connection_uses_the_auth_host_and_credential_store() {
    let harness = common::build_harness();
    let events = harness.submit_and_wait(connect_command()).await;
    match common::completed(&events) {
        CommandResult::AccountConnected { account } => {
            assert_eq!(account.provider, ProviderId::Gdrive);
            assert_eq!(account.status, types::AccountStatus::Active);
        }
        other => panic!("unexpected result {other:?}"),
    }
    assert!(harness.credstore.probe().is_ok());
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].status, types::AccountStatus::Active);
    assert_eq!(accounts[0].role, types::AccountRole::Master);
}
#[tokio::test]
async fn a_connected_account_is_pending_again_after_restart() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    let connected = harness.submit_and_wait(connect_command()).await;
    let account_id = match common::completed(&connected) {
        protocol::CommandResult::AccountConnected { account } => account.account_id,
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
    assert!(matches!(common::completed(&created), protocol::CommandResult::VaultCreated { .. }));
}
#[tokio::test]
async fn restarting_before_vault_creation_keeps_master_selection_deterministic() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    for _ in 0..2 {
        let connected = harness.submit_and_wait(connect_command()).await;
        assert!(matches!(
            common::completed(&connected),
            protocol::CommandResult::AccountConnected { .. }
        ));
    }

    let restarted = harness.restart(path.clone(), 1);
    let created = restarted.submit_and_wait(create_command()).await;
    assert!(matches!(common::completed(&created), protocol::CommandResult::VaultCreated { .. }));

    let accounts = match restarted.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let master = accounts
        .iter()
        .find(|account| account.role == types::AccountRole::Master)
        .expect("master account");
    let stored = db::Database::open(&path).unwrap().accounts().unwrap();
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
    assert_eq!(accounts[0].role, types::AccountRole::Master);
}
#[tokio::test]
async fn a_second_vault_creation_is_rejected() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let events = harness.submit_and_wait(create_command()).await;
    let error = common::failed(&events);
    assert_eq!(error.code.as_str(), "app.vault.exists");
    assert_eq!(error.kind, types::ErrorKind::Conflict);
}
#[tokio::test]
async fn creating_a_vault_with_an_empty_password_is_rejected() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    let events = harness
        .submit_and_wait(Command::CreateVault {
            password: SecretString::new(""),
            encryption_default: EncryptionMode::Plain,
        })
        .await;
    let error = common::failed(&events);
    assert_eq!(error.code.as_str(), "app.vault.password_required");
    assert_eq!(error.kind, types::ErrorKind::UserActionRequired);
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
    assert_eq!(error.kind, types::ErrorKind::UserActionRequired);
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
    use credstore::CredentialSlot;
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
async fn a_failed_recovery_unlock_upload_leaves_the_journal_for_rollback() {
    use credstore::CredentialSlot;
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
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
        .arm_failure_after(credentials.as_bytes(), "begin_upload", "provider.transient", None, 1)
        .unwrap();
    let request_id = harness.request_id();
    let failed = harness
        .submit_and_wait_with_id(
            request_id,
            Command::UnlockWithRecoveryKey {
                recovery_key: SecretString::new(old_key.clone()),
                new_password: SecretString::new(common::NEW_PASSWORD),
            },
        )
        .await;
    assert_eq!(common::failed(&failed).code.as_str(), "provider.transient");

    let database = db::Database::open(&path).unwrap();
    let entry = database.journal_entry(request_id).unwrap().expect("the journal row exists");
    assert_eq!(entry.kind, db::JournalKind::RecoverySetReplacement);
    assert_eq!(entry.state, db::JournalState::Pending);

    harness
        .factory
        .arm_failure(credentials.as_bytes(), "revoke", "provider.transient", None)
        .expect("disarm the staged failure");
    let unlocked = harness
        .submit_and_wait(Command::UnlockWithRecoveryKey {
            recovery_key: SecretString::new(old_key),
            new_password: SecretString::new(common::NEW_PASSWORD),
        })
        .await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
}

#[tokio::test]
async fn confirming_recovery_keys_is_idempotent() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let without_pending = harness.submit_and_wait(Command::ConfirmRecoveryKeysSaved).await;
    assert!(matches!(common::completed(&without_pending), CommandResult::RecoveryKeysConfirmed));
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
    let repeated = harness.submit_and_wait(Command::ConfirmRecoveryKeysSaved).await;
    assert!(matches!(common::completed(&repeated), CommandResult::RecoveryKeysConfirmed));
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
async fn changing_to_an_empty_password_is_rejected() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let events = harness
        .submit_and_wait(Command::ChangePassword {
            current_password: SecretString::new(common::PASSWORD),
            new_password: SecretString::new(""),
        })
        .await;
    let error = common::failed(&events);
    assert_eq!(error.code.as_str(), "app.vault.password_required");
    assert_eq!(error.kind, types::ErrorKind::UserActionRequired);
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
async fn recovery_unlock_with_an_empty_new_password_is_rejected() {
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
    let events = harness
        .submit_and_wait(Command::UnlockWithRecoveryKey {
            recovery_key: SecretString::new(key),
            new_password: SecretString::new(""),
        })
        .await;
    let error = common::failed(&events);
    assert_eq!(error.code.as_str(), "app.vault.password_required");
    assert_eq!(error.kind, types::ErrorKind::UserActionRequired);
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

#[tokio::test]
async fn rotation_with_invalid_password_preserves_recovery_acknowledged() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let ack = harness.submit_and_wait(Command::AcknowledgeRecoveryKeys).await;
    assert!(matches!(common::completed(&ack), CommandResult::RecoveryKeysAcknowledged));
    match harness.query(Query::GetRecoveryStatus).await {
        QueryReply::Ok(QueryResult::RecoveryStatus(status)) => assert!(status.acknowledged),
        other => panic!("unexpected reply {other:?}"),
    }

    let failed = harness
        .submit_and_wait(Command::RotateVaultKey { password: SecretString::new("wrong-password") })
        .await;
    assert_eq!(common::failed(&failed).code.as_str(), "app.vault.invalid_password");

    match harness.query(Query::GetRecoveryStatus).await {
        QueryReply::Ok(QueryResult::RecoveryStatus(status)) => assert!(status.acknowledged),
        other => panic!("unexpected reply {other:?}"),
    }
}

#[tokio::test]
async fn rotation_persists_started_journal_before_committing_rotation_started() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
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
    let credentials = harness
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, accounts[0].account_id))
        .unwrap()
        .unwrap();
    harness
        .factory
        .arm_failure(credentials.as_bytes(), "begin_upload", "provider.transient", None)
        .unwrap();

    let failed = harness
        .submit_and_wait(Command::RotateVaultKey { password: SecretString::new(common::PASSWORD) })
        .await;
    assert_eq!(common::failed(&failed).kind, types::ErrorKind::Transient);
    drop(harness);

    let database = db::Database::open(&path).unwrap();
    let entries = database.journal_entries(Some(db::JournalKind::VaultKeyRotation)).unwrap();
    assert!(!entries.is_empty(), "started key journal should be persisted before commit_ops");
}

const STALE_ROTATION_LOOKUP: &str = "0123456789abcdef0123456789abcdef";
const STALE_CONFIRM_LOOKUP: &str = "fedcba9876543210fedcba9876543210";

fn lookups(keys: &protocol::RecoveryKeySet) -> Vec<String> {
    keys.keys()
        .iter()
        .map(|key| {
            let recovery = crypto::RecoveryKey::parse(key.expose_secret()).expect("recovery key");
            crypto::derive_recovery_lookup(&recovery).expect("recovery lookup").to_lower_hex()
        })
        .collect()
}

async fn role_accounts(harness: &common::Harness) -> (types::AccountId, Option<types::AccountId>) {
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let master = accounts
        .iter()
        .find(|account| account.role == types::AccountRole::Master)
        .expect("master account")
        .account_id;
    let backup = accounts
        .iter()
        .find(|account| account.role == types::AccountRole::Backup)
        .map(|account| account.account_id);
    (master, backup)
}

async fn account_provider(
    harness: &common::Harness,
    vault_id: types::VaultId,
    account_id: types::AccountId,
) -> Box<dyn provider_api::StorageProvider> {
    let credentials = harness
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, account_id))
        .expect("credential load")
        .expect("oauth credentials");
    harness.factory.restore(credentials.as_bytes()).expect("provider restore")
}

async fn recovery_names(
    harness: &common::Harness,
    vault_id: types::VaultId,
    account_id: types::AccountId,
) -> Vec<String> {
    let provider = account_provider(harness, vault_id, account_id).await;
    let recovery =
        provider.ensure_location(LocationKind::Recovery).await.expect("recovery location");
    let page = provider
        .list_page(
            &recovery,
            &PageRequest { page_size: 1000, page_token: None },
            &CancelFlag::new(),
        )
        .await
        .expect("recovery listing");
    page.items
        .iter()
        .filter_map(|object| std::str::from_utf8(&object.name).ok().map(str::to_owned))
        .collect()
}

async fn upload_stale_recovery_copy(
    harness: &common::Harness,
    vault_id: types::VaultId,
    account_id: types::AccountId,
    name: &str,
) {
    let provider = account_provider(harness, vault_id, account_id).await;
    let recovery =
        provider.ensure_location(LocationKind::Recovery).await.expect("recovery location");
    let object = ObjectName::from_bytes(name.as_bytes()).expect("object name");
    sync::upload_object(
        &*provider,
        &recovery,
        &object,
        b"stale recovery copy",
        &MimeType::from_bytes(b"application/octet-stream").expect("mime"),
        &CancelFlag::new(),
    )
    .await
    .expect("stale upload");
}

#[tokio::test]
async fn rotation_prunes_every_recovery_copy_outside_the_new_set() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let (vault_id, old_keys) = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, recovery_keys, .. } => {
            (*vault_id, recovery_keys.clone().expect("initial recovery set"))
        }
        other => panic!("unexpected result {other:?}"),
    };
    let old_lookups = lookups(&old_keys);
    let (master, _) = role_accounts(&harness).await;
    assert!(!old_lookups.iter().any(|lookup| lookup == STALE_ROTATION_LOOKUP));
    upload_stale_recovery_copy(&harness, vault_id, master, STALE_ROTATION_LOOKUP).await;

    let rotated = harness
        .submit_and_wait(Command::RotateVaultKey { password: SecretString::new(common::PASSWORD) })
        .await;
    let new_keys = match common::completed(&rotated) {
        CommandResult::VaultKeyRotated { recovery_keys, .. } => {
            recovery_keys.clone().expect("rotated recovery set")
        }
        other => panic!("unexpected result {other:?}"),
    };
    let new_lookups = lookups(&new_keys);

    let names = recovery_names(&harness, vault_id, master).await;
    assert_eq!(names.len(), 5, "only the rotated set survives: {names:?}");
    assert!(!names.iter().any(|name| name == STALE_ROTATION_LOOKUP));
    assert!(old_lookups.iter().all(|lookup| !names.contains(lookup)));
    assert!(new_lookups.iter().all(|lookup| names.contains(lookup)));
}

#[tokio::test]
async fn confirming_with_an_empty_lookup_set_keeps_every_recovery_copy() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let request_id = RequestId::from_uuid(Uuid::new_v4());
    let payload = app::encode_key_journal_payload("new_copies_uploaded", &[]).unwrap();
    let now = Timestamp { unix_ms: common::START_MS + 40 };
    {
        let mut database = db::Database::open(&path).unwrap();
        database
            .append_journal(request_id, db::JournalKind::RecoverySetReplacement, &payload, now)
            .unwrap();
    }

    let confirmed = harness.submit_and_wait(Command::ConfirmRecoveryKeysSaved).await;
    assert!(matches!(common::completed(&confirmed), CommandResult::RecoveryKeysConfirmed));

    match harness.query(Query::GetRecoveryStatus).await {
        QueryReply::Ok(QueryResult::RecoveryStatus(status)) => {
            assert_eq!(status.copies_present, 5);
        }
        other => panic!("unexpected reply {other:?}"),
    }
}

#[tokio::test]
async fn confirming_recovery_keys_prunes_stale_copies_on_master_and_backup() {
    let harness = common::build_harness_quiet();
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let (vault_id, old_keys) = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, recovery_keys, .. } => {
            (*vault_id, recovery_keys.clone().expect("initial recovery set"))
        }
        other => panic!("unexpected result {other:?}"),
    };
    let old_lookups = lookups(&old_keys);
    let (master, backup) = role_accounts(&harness).await;
    let backup = backup.expect("backup account");
    let regenerated = harness
        .submit_and_wait(Command::RegenerateRecoveryKeys {
            password: SecretString::new(common::PASSWORD),
        })
        .await;
    let new_keys = match common::completed(&regenerated) {
        CommandResult::RecoveryKeysRegenerated { keys } => keys.clone(),
        other => panic!("unexpected result {other:?}"),
    };
    let new_lookups = lookups(&new_keys);
    assert!(!old_lookups
        .iter()
        .chain(new_lookups.iter())
        .any(|lookup| lookup == STALE_CONFIRM_LOOKUP));
    for account in [master, backup] {
        upload_stale_recovery_copy(&harness, vault_id, account, STALE_CONFIRM_LOOKUP).await;
    }

    let confirmed = harness.submit_and_wait(Command::ConfirmRecoveryKeysSaved).await;
    assert!(matches!(common::completed(&confirmed), CommandResult::RecoveryKeysConfirmed));

    for account in [master, backup] {
        let names = recovery_names(&harness, vault_id, account).await;
        assert_eq!(names.len(), 5, "only the confirmed set survives: {names:?}");
        assert!(!names.iter().any(|name| name == STALE_CONFIRM_LOOKUP));
        assert!(old_lookups.iter().all(|lookup| !names.contains(lookup)));
        assert!(new_lookups.iter().all(|lookup| names.contains(lookup)));
    }
}

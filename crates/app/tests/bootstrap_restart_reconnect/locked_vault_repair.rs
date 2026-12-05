use super::{build_app, connect_command, create_command, query, reconnect_command, submit};

use super::*;

#[tokio::test]
async fn a_healthy_active_account_can_be_reconnected_while_the_vault_is_locked() {
    let path = common::temp_database_path();
    let inner = Arc::new(
        provider_local::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let factory = Arc::new(StableIdentityFactory { inner, identity: Mutex::new(None) });
    let credstore = Arc::new(MemoryCredStore::new());
    let (first_app, first_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let connected = submit(&first_handle, connect_command()).await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let created = submit(&first_handle, create_command()).await;
    let vault = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    credstore.delete(&CredentialSlot::vault_keys(vault)).unwrap();
    drop(first_handle);
    drop(first_app);

    let (_second_app, second_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let reconnected = submit(&second_handle, reconnect_command(account_id)).await;
    assert!(matches!(common::completed(&reconnected), CommandResult::AccountConnected { .. }));
    match query(&second_handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => {
            assert_eq!(list.accounts.len(), 1);
            assert_eq!(list.accounts[0].display_identifier, "user-1@mock.local");
        }
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn a_locked_vault_repair_does_not_rewrite_account_metadata() {
    let path = common::temp_database_path();
    let inner = Arc::new(
        provider_local::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let factory = Arc::new(StableIdentityFactory { inner, identity: Mutex::new(None) });
    let credstore = Arc::new(MemoryCredStore::new());
    let (first_app, first_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let connected = submit(&first_handle, connect_command()).await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let created = submit(&first_handle, create_command()).await;
    let vault = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    credstore.delete(&CredentialSlot::oauth_account(vault, account_id)).unwrap();
    credstore.delete(&CredentialSlot::vault_keys(vault)).unwrap();
    drop(first_handle);
    drop(first_app);

    let (_second_app, second_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    match query(&second_handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => assert_eq!(list.accounts.len(), 1),
        other => panic!("unexpected reply {other:?}"),
    }
    let locked = submit(
        &second_handle,
        Command::UnlockVault { password: SecretString::new(common::PASSWORD) },
    )
    .await;
    assert_eq!(common::failed(&locked).code.as_str(), "app.account.credential_missing");
    let reconnected = submit(&second_handle, reconnect_command(account_id)).await;
    assert!(matches!(common::completed(&reconnected), CommandResult::AccountConnected { .. }));
    match query(&second_handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => {
            assert_eq!(list.accounts.len(), 1);
            assert_eq!(list.accounts[0].display_identifier, "user-1@mock.local");
        }
        other => panic!("unexpected reply {other:?}"),
    }
    let unlocked = submit(
        &second_handle,
        Command::UnlockVault { password: SecretString::new(common::PASSWORD) },
    )
    .await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    match query(&second_handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => {
            assert_eq!(list.accounts.len(), 1);
            assert_eq!(list.accounts[0].display_identifier, "user-1@mock.local");
        }
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn a_locked_vault_repair_rejects_a_different_account_identity() {
    let path = common::temp_database_path();
    let inner = Arc::new(
        provider_local::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let factory = Arc::new(StableIdentityFactory { inner, identity: Mutex::new(None) });
    let credstore = Arc::new(MemoryCredStore::new());
    let (first_app, first_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let connected = submit(&first_handle, connect_command()).await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let created = submit(&first_handle, create_command()).await;
    let vault = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    credstore.delete(&CredentialSlot::oauth_account(vault, account_id)).unwrap();
    credstore.delete(&CredentialSlot::vault_keys(vault)).unwrap();
    drop(first_handle);
    drop(first_app);

    let changed_factory = Arc::new(DisplayChangingFactory {
        inner: Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        display: validate_display_identifier("user-1-changed@mock.local").expect("display"),
    });
    let (_second_app, second_handle) = build_app(
        path.clone(),
        Arc::clone(&changed_factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let locked = submit(
        &second_handle,
        Command::UnlockVault { password: SecretString::new(common::PASSWORD) },
    )
    .await;
    assert_eq!(common::failed(&locked).code.as_str(), "app.account.credential_missing");
    let reconnected = submit(&second_handle, reconnect_command(account_id)).await;
    assert_eq!(common::failed(&reconnected).code.as_str(), "app.vault.locked");
    assert!(credstore.load(&CredentialSlot::oauth_account(vault, account_id)).unwrap().is_none());
    let record = db::Database::open(&path).unwrap().account(account_id).unwrap().expect("account");
    assert_eq!(record.display_identifier, "user-1@mock.local");
}
#[tokio::test]
async fn a_vaulted_reconnect_cannot_resurrect_a_stale_bootstrap_credential() {
    let path = common::temp_database_path();
    let factory = Arc::new(
        provider_local::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let credstore = Arc::new(FailingDeleteCredStore {
        inner: Arc::new(MemoryCredStore::new()),
        fail_delete: AtomicBool::new(false),
        fail_next_delete: AtomicBool::new(false),
        deletes: Mutex::new(Vec::new()),
    });
    let (first_app, first_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let connected = submit(&first_handle, connect_command()).await;
    let master_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    let original = credstore
        .load(&CredentialSlot::oauth_account(bootstrap, master_id))
        .unwrap()
        .expect("bootstrap credential");
    let created = submit(&first_handle, create_command()).await;
    let vault = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let connected_secondary = submit(&first_handle, connect_command()).await;
    let account_id = match common::completed(&connected_secondary) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    credstore.store(&CredentialSlot::oauth_account(bootstrap, account_id), &original).unwrap();
    db::Database::open(&path).unwrap().set_bootstrap_vault_id(bootstrap).unwrap();
    drop(first_handle);
    drop(first_app);

    let changed_factory = Arc::new(DisplayChangingFactory {
        inner: Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        display: validate_display_identifier("user-1-changed@mock.local").expect("display"),
    });
    credstore.arm();
    let (second_app, second_handle) = build_app(
        path.clone(),
        Arc::clone(&changed_factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    assert!(credstore
        .load(&CredentialSlot::oauth_account(bootstrap, account_id))
        .unwrap()
        .is_some());
    credstore.disarm();
    let disconnected = submit(&second_handle, Command::DisconnectAccount { account_id }).await;
    assert!(matches!(common::completed(&disconnected), CommandResult::AccountDisconnected { .. }));
    let reconnected = submit(&second_handle, reconnect_command(account_id)).await;
    assert!(matches!(common::completed(&reconnected), CommandResult::AccountConnected { .. }));
    assert!(credstore
        .load(&CredentialSlot::oauth_account(bootstrap, account_id))
        .unwrap()
        .is_none());
    let current = credstore
        .load(&CredentialSlot::oauth_account(vault, account_id))
        .unwrap()
        .expect("vault credential");
    assert_ne!(current.as_bytes(), original.as_bytes());
    credstore.delete(&CredentialSlot::oauth_account(vault, account_id)).unwrap();
    credstore.delete(&CredentialSlot::oauth_account(vault, master_id)).unwrap();
    drop(second_handle);
    drop(second_app);

    let (_third_app, third_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    match query(&third_handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => {
            assert_eq!(list.accounts.len(), 2);
            let account = list
                .accounts
                .iter()
                .find(|account| account.account_id == account_id)
                .expect("account");
            assert_eq!(account.display_identifier, "user-1-changed@mock.local");
        }
        other => panic!("unexpected reply {other:?}"),
    }
    assert!(credstore.load(&CredentialSlot::oauth_account(vault, account_id)).unwrap().is_none());
    let unlocked = submit(
        &third_handle,
        Command::UnlockVault { password: SecretString::new(common::PASSWORD) },
    )
    .await;
    assert_eq!(common::failed(&unlocked).code.as_str(), "app.account.credential_missing");
}
#[tokio::test]
async fn a_disconnected_account_cannot_be_reconnected_while_the_vault_is_locked() {
    let path = common::temp_database_path();
    let factory = Arc::new(
        provider_local::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let credstore = Arc::new(MemoryCredStore::new());
    let (first_app, first_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let primary = submit(&first_handle, connect_command()).await;
    let _ = match common::completed(&primary) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let created = submit(&first_handle, create_command()).await;
    let vault = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let secondary = submit(&first_handle, connect_command()).await;
    let secondary_id = match common::completed(&secondary) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let disconnected =
        submit(&first_handle, Command::DisconnectAccount { account_id: secondary_id }).await;
    assert!(matches!(common::completed(&disconnected), CommandResult::AccountDisconnected { .. }));
    credstore.delete(&CredentialSlot::vault_keys(vault)).unwrap();
    drop(first_handle);
    drop(first_app);

    let (_second_app, second_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let failed = submit(&second_handle, reconnect_command(secondary_id)).await;
    assert_eq!(common::failed(&failed).code.as_str(), "app.vault.locked");
    let database = db::Database::open(&path).unwrap();
    assert_eq!(
        database.account(secondary_id).unwrap().unwrap().status,
        types::AccountStatus::Disconnected
    );
}
#[tokio::test]
async fn a_reconnect_cannot_take_another_accounts_display_identifier() {
    let path = common::temp_database_path();
    let factory = Arc::new(
        provider_local::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let credstore = Arc::new(MemoryCredStore::new());
    let (_app, handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let primary = submit(&handle, connect_command()).await;
    let primary_id = match common::completed(&primary) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let secondary = submit(&handle, connect_command()).await;
    let (secondary_id, display) = match common::completed(&secondary) {
        CommandResult::AccountConnected { account } => {
            (account.account_id, account.display_identifier.clone())
        }
        other => panic!("unexpected result {other:?}"),
    };
    let mut database = db::Database::open(&path).unwrap();
    let mut primary_record = database.account(primary_id).unwrap().unwrap();
    primary_record.display_identifier = display.clone();
    database.update_bootstrap_account(&primary_record).unwrap();
    let before = database.account(secondary_id).unwrap().unwrap();
    let bootstrap = CredentialSlot::oauth_account(
        database.bootstrap_vault_id().unwrap().unwrap(),
        secondary_id,
    );
    credstore.delete(&bootstrap).unwrap();
    drop(handle);
    drop(_app);

    let identity = (
        provider_api::validate_display_identifier(&display).expect("display"),
        provider_api::validate_credentials(&[1, 0, 0, 0, 0, 0, 0, 0, 2]).expect("credentials"),
    );
    let stable = Arc::new(StableIdentityFactory {
        inner: Arc::clone(&factory),
        identity: Mutex::new(Some(identity)),
    });
    let (_second_app, second_handle) = build_app(
        path.clone(),
        Arc::clone(&stable) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let failed = submit(&second_handle, reconnect_command(secondary_id)).await;
    assert_eq!(common::failed(&failed).code.as_str(), "app.account.exists");
    let after = db::Database::open(&path).unwrap().account(secondary_id).unwrap().unwrap();
    assert_eq!(after.display_identifier, before.display_identifier);
}

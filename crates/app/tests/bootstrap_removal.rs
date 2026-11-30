#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![allow(dead_code, unused_imports)]

mod common;

include!("support/bootstrap_imports.rs");
include!("support/bootstrap_factories.rs");
include!("support/bootstrap_credstores.rs");
include!("support/bootstrap_providers.rs");
include!("support/bootstrap_harness.rs");

#[tokio::test]
async fn an_interrupted_account_can_be_removed_before_the_vault_exists() {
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
    let connected = submit(&handle, connect_command()).await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    let source = CredentialSlot::oauth_account(bootstrap, account_id);
    assert!(credstore.load(&source).unwrap().is_some());

    let removed = submit(&handle, Command::RemoveAccount { account_id }).await;
    assert!(matches!(common::completed(&removed), CommandResult::AccountRemoved { .. }));

    assert!(credstore.load(&source).unwrap().is_none());
    let database = db::Database::open(&path).unwrap();
    assert!(database.accounts().unwrap().is_empty());
    assert_eq!(database.bootstrap_vault_id().unwrap(), None);
    match query(&handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => assert!(list.accounts.is_empty()),
        other => panic!("unexpected reply {other:?}"),
    }
}

#[tokio::test]
async fn a_failed_pre_vault_credential_cleanup_keeps_the_account_retryable() {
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
    let credstore = Arc::new(FailingDeleteCredStore {
        inner: Arc::new(MemoryCredStore::new()),
        fail_delete: AtomicBool::new(false),
        fail_next_delete: AtomicBool::new(false),
        deletes: Mutex::new(Vec::new()),
    });
    let (_app, handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let connected = submit(&handle, connect_command()).await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    let slot = CredentialSlot::oauth_account(bootstrap, account_id);
    let credential = credstore.load(&slot).unwrap().expect("credential");

    credstore.arm();
    let removed = submit(&handle, Command::RemoveAccount { account_id }).await;
    credstore.disarm();
    assert_eq!(common::failed(&removed).code.as_str(), "credstore.unavailable");

    assert!(credstore.load(&slot).unwrap().is_some());
    assert!(credstore.deleted_slots().contains(&slot));
    let provider = factory.restore(credential.as_bytes()).expect("provider");
    assert!(provider.account_info().await.is_ok());
    let database = db::Database::open(&path).unwrap();
    assert_eq!(database.accounts().unwrap().len(), 1);
    assert_eq!(database.bootstrap_vault_id().unwrap(), Some(bootstrap));
    match query(&handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => assert_eq!(list.accounts.len(), 1),
        other => panic!("unexpected reply {other:?}"),
    }
}

#[tokio::test]
async fn a_failed_source_cleanup_keeps_bootstrap_metadata_for_recovery() {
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
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    let source = CredentialSlot::oauth_account(bootstrap, account_id);

    credstore.arm();
    let created = submit(&first_handle, create_command()).await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));

    assert!(credstore.load(&source).unwrap().is_some());
    let database = db::Database::open(&path).unwrap();
    assert_eq!(database.bootstrap_vault_id().unwrap(), Some(bootstrap));
    drop(first_handle);
    drop(first_app);

    credstore.disarm();
    let (_second_app, second_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    match query(&second_handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => assert_eq!(list.accounts.len(), 1),
        other => panic!("unexpected reply {other:?}"),
    }
    assert!(credstore.load(&source).unwrap().is_none());
    let database = db::Database::open(&path).unwrap();
    assert_eq!(database.bootstrap_vault_id().unwrap(), None);
}

#[tokio::test]
async fn an_unrestorable_vault_credential_keeps_the_bootstrap_fallback() {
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
    let credstore = Arc::new(FailingDeleteCredStore {
        inner: Arc::new(MemoryCredStore::new()),
        fail_delete: AtomicBool::new(false),
        fail_next_delete: AtomicBool::new(false),
        deletes: Mutex::new(Vec::new()),
    });
    let (first_app, first_handle) = build_app(
        path.clone(),
        Arc::clone(&inner) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let connected = submit(&first_handle, connect_command()).await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    let source = CredentialSlot::oauth_account(bootstrap, account_id);

    credstore.arm();
    let created = submit(&first_handle, create_command()).await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));
    assert!(credstore.load(&source).unwrap().is_some());
    drop(first_handle);
    drop(first_app);

    credstore.disarm();
    let failing = Arc::new(FailFirstRestoresFactory::new(Arc::clone(&inner), 1));
    let (_second_app, second_handle) = build_app(
        path.clone(),
        Arc::clone(&failing) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    match query(&second_handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => assert_eq!(list.accounts.len(), 1),
        other => panic!("unexpected reply {other:?}"),
    }
    assert!(credstore.load(&source).unwrap().is_some());
    let database = db::Database::open(&path).unwrap();
    assert_eq!(database.bootstrap_vault_id().unwrap(), Some(bootstrap));
}

#[tokio::test]
async fn a_stale_bootstrap_credential_is_removed_when_its_account_is_removed() {
    let path = common::temp_database_path();
    let factory = Arc::new(
        provider_local::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            2,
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
    let (_app, handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let first = submit(&handle, connect_command()).await;
    let master_id = match common::completed(&first) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let second = submit(&handle, connect_command()).await;
    let secondary_id = match common::completed(&second) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();

    credstore.arm();
    let created = submit(&handle, create_command()).await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));
    credstore.disarm();

    let stale = CredentialSlot::oauth_account(bootstrap, secondary_id);
    assert!(credstore.load(&stale).unwrap().is_some());

    let removed = submit(&handle, Command::RemoveAccount { account_id: secondary_id }).await;
    assert!(matches!(common::completed(&removed), CommandResult::AccountRemoved { .. }));

    assert!(credstore.load(&stale).unwrap().is_none());
    assert!(credstore
        .load(&CredentialSlot::oauth_account(bootstrap, master_id))
        .unwrap()
        .is_some());
}

#[tokio::test]
async fn a_late_failure_after_migration_restores_completed_account_credentials() {
    let path = common::temp_database_path();
    let factory = Arc::new(
        provider_local::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            2,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let inner = Arc::new(MemoryCredStore::new());
    let credstore = Arc::new(FailingSecondaryTargetCredStore {
        inner: Arc::clone(&inner),
        target: Mutex::new(None),
        fail: AtomicBool::new(false),
        stores: Mutex::new(Vec::new()),
    });
    let (_app, handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let first = submit(&handle, connect_command()).await;
    let master_id = match common::completed(&first) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let second = submit(&handle, connect_command()).await;
    let secondary_id = match common::completed(&second) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();

    inner.delete(&CredentialSlot::oauth_account(bootstrap, secondary_id)).unwrap();
    credstore.arm(secondary_id, bootstrap);
    let failed = submit(&handle, create_command()).await;
    assert_eq!(common::failed(&failed).code.as_str(), "credstore.unavailable");

    let target = credstore
        .stored_slots()
        .into_iter()
        .find(|slot| slot.account_id() == Some(master_id) && slot.vault_id() != bootstrap)
        .expect("the master credential was migrated");
    assert!(inner.load(&target).unwrap().is_none());
    assert!(inner.load(&CredentialSlot::oauth_account(bootstrap, master_id)).unwrap().is_some());
}

#[tokio::test]
async fn a_late_failure_leaves_no_partial_vault_or_credential_move() {
    let path = common::temp_database_path();
    let inner = Arc::new(
        provider_local::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            3,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let factory = Arc::new(FailSecondRestoreFactory {
        inner,
        armed: AtomicBool::new(false),
        count: AtomicUsize::new(0),
    });
    let credstore = Arc::new(FailingSecondaryTargetCredStore {
        inner: Arc::new(MemoryCredStore::new()),
        target: Mutex::new(None),
        fail: AtomicBool::new(false),
        stores: Mutex::new(Vec::new()),
    });
    let (_app, handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let mut account_ids = Vec::new();
    for _ in 0..3 {
        let connected = submit(&handle, connect_command()).await;
        match common::completed(&connected) {
            CommandResult::AccountConnected { account } => account_ids.push(account.account_id),
            other => panic!("unexpected result {other:?}"),
        }
    }
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    credstore.delete(&CredentialSlot::oauth_account(bootstrap, account_ids[2])).unwrap();
    factory.arm();
    credstore.arm(account_ids[2], bootstrap);

    let failed = submit(&handle, create_command()).await;
    assert_eq!(common::failed(&failed).code.as_str(), "credstore.unavailable");
    assert!(db::Database::open(&path).unwrap().vault_id().unwrap().is_none());
    assert!(credstore
        .inner
        .load(&CredentialSlot::oauth_account(bootstrap, account_ids[1]))
        .unwrap()
        .is_some());
    let migrated = credstore
        .stored_slots()
        .into_iter()
        .find(|slot| slot.account_id() == Some(account_ids[1]) && slot.vault_id() != bootstrap)
        .expect("the skipped secondary was migrated");
    assert!(credstore.inner.load(&migrated).unwrap().is_none());

    credstore.disarm();
    let created = submit(&handle, create_command()).await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));
}

#[tokio::test]
async fn a_failed_skipped_secondary_restore_keeps_its_bootstrap_credential() {
    let path = common::temp_database_path();
    let mut credentials = vec![1_u8];
    credentials.extend_from_slice(&2_u64.to_be_bytes());
    let factory = Arc::new(FailingAccountRestoreFactory {
        inner: Arc::new(
            provider_local::build_factory(
                Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
                2,
                true,
                QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
            )
            .expect("factory"),
        ),
        credentials,
        armed: AtomicBool::new(false),
    });
    let credstore = Arc::new(FailingSecondaryTargetCredStore {
        inner: Arc::new(MemoryCredStore::new()),
        target: Mutex::new(None),
        fail: AtomicBool::new(false),
        stores: Mutex::new(Vec::new()),
    });
    let (_app, handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let mut account_ids = Vec::new();
    for _ in 0..2 {
        let connected = submit(&handle, connect_command()).await;
        match common::completed(&connected) {
            CommandResult::AccountConnected { account } => account_ids.push(account.account_id),
            other => panic!("unexpected result {other:?}"),
        }
    }
    factory.armed.store(true, Ordering::SeqCst);
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();

    let created = submit(&handle, create_command()).await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));
    assert!(credstore
        .inner
        .load(&CredentialSlot::oauth_account(bootstrap, account_ids[1]))
        .unwrap()
        .is_some());
    let migrated = credstore
        .stored_slots()
        .into_iter()
        .find(|slot| slot.account_id() == Some(account_ids[1]) && slot.vault_id() != bootstrap)
        .expect("the skipped secondary restore was attempted");
    assert!(credstore.inner.load(&migrated).unwrap().is_none());
    match query(&handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => assert_eq!(list.accounts.len(), 2),
        other => panic!("unexpected reply {other:?}"),
    }
}

#[tokio::test]
async fn a_failed_removal_tries_both_credential_slots_and_keeps_the_account_retryable() {
    let path = common::temp_database_path();
    let factory = Arc::new(
        provider_local::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            2,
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
    let (_app, handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let first = submit(&handle, connect_command()).await;
    let _master_id = match common::completed(&first) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let second = submit(&handle, connect_command()).await;
    let secondary_id = match common::completed(&second) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let database = db::Database::open(&path).unwrap();
    let bootstrap = database.bootstrap_vault_id().unwrap().unwrap();

    credstore.arm();
    let created = submit(&handle, create_command()).await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));
    credstore.disarm();
    let vault = db::Database::open(&path).unwrap().vault_id().unwrap().unwrap();
    let vault_slot = CredentialSlot::oauth_account(vault, secondary_id);
    let stale_slot = CredentialSlot::oauth_account(bootstrap, secondary_id);
    credstore.deletes.lock().unwrap().clear();

    credstore.fail_next_delete();
    let failed = submit(&handle, Command::RemoveAccount { account_id: secondary_id }).await;
    assert_eq!(common::failed(&failed).code.as_str(), "credstore.unavailable");
    let deleted = credstore.deleted_slots();
    assert!(deleted.contains(&vault_slot));
    assert!(deleted.contains(&stale_slot));
    assert!(credstore.load(&vault_slot).unwrap().is_some());
    assert!(credstore.load(&stale_slot).unwrap().is_some());

    let removed = submit(&handle, Command::RemoveAccount { account_id: secondary_id }).await;
    assert!(matches!(common::completed(&removed), CommandResult::AccountRemoved { .. }));
    assert!(credstore.load(&vault_slot).unwrap().is_none());
    assert!(credstore.load(&stale_slot).unwrap().is_none());
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![allow(dead_code, unused_imports)]

mod common;

include!("support/bootstrap.rs");

#[tokio::test]
async fn a_rotated_credential_still_updates_the_vault_slot_after_creation() {
    let path = common::temp_database_path();
    let inner = Arc::new(
        unifs_provider_mock::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let factory = Arc::new(CapturingFactory {
        inner,
        updates: Mutex::new(Vec::new()),
        fail_restore: AtomicBool::new(false),
    });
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
    let bootstrap = unifs_db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    factory.take_updates();

    let created = submit(&handle, create_command()).await;
    let vault = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let updates = factory.take_updates();
    assert_eq!(updates.len(), 1);
    updates[0].update(b"rotated credentials").expect("update");

    let actual = CredentialSlot::oauth_account(*vault, account_id);
    let stale = CredentialSlot::oauth_account(bootstrap, account_id);
    let stored = credstore.load(&actual).expect("load").expect("credential");
    assert_eq!(stored.as_bytes(), b"rotated credentials");
    assert!(credstore.load(&stale).expect("load").is_none());
    assert_eq!(unifs_db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap(), None);
}

#[tokio::test]
async fn a_transient_pending_restore_fault_keeps_the_account() {
    let path = common::temp_database_path();
    let clock = Arc::new(build_manual_clock(common::START_MS).expect("clock"));
    let inner = Arc::new(
        unifs_provider_mock::build_factory(
            Arc::clone(&clock) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let factory = Arc::new(FailingRestoreFactory { inner, fail_restore: AtomicBool::new(false) });
    let credstore = Arc::new(MemoryCredStore::new());

    let (_first_app, first_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let connected = submit(&first_handle, connect_command()).await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };

    factory.fail_next_restore();
    let (_second_app, second_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    match query(&second_handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => assert_eq!(list.accounts.len(), 1),
        other => panic!("unexpected reply {other:?}"),
    }

    let reconnected = submit(&second_handle, reconnect_command(account_id)).await;
    assert!(matches!(common::completed(&reconnected), CommandResult::AccountConnected { .. }));
}

#[tokio::test]
async fn a_credential_read_fault_can_be_repaired_by_reconnecting() {
    let path = common::temp_database_path();
    let inner = Arc::new(
        unifs_provider_mock::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let factory = Arc::new(StableIdentityFactory { inner, identity: Mutex::new(None) });
    let credstore = Arc::new(FailingLoadCredStore {
        inner: Arc::new(MemoryCredStore::new()),
        fail_load: AtomicBool::new(false),
    });

    let (_first_app, first_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let connected = submit(&first_handle, connect_command()).await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };

    credstore.fail_next_load();
    let (_second_app, second_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    match query(&second_handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => assert_eq!(list.accounts.len(), 1),
        other => panic!("unexpected reply {other:?}"),
    }

    let reconnected = submit(&second_handle, reconnect_command(account_id)).await;
    assert!(matches!(common::completed(&reconnected), CommandResult::AccountConnected { .. }));
    match query(&second_handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => assert_eq!(list.accounts.len(), 1),
        other => panic!("unexpected reply {other:?}"),
    }
}

#[tokio::test]
async fn a_missing_credential_reports_a_reconnectable_code() {
    let path = common::temp_database_path();
    let factory = Arc::new(
        unifs_provider_mock::build_factory(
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
    let bootstrap = unifs_db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    credstore.delete(&CredentialSlot::oauth_account(bootstrap, account_id)).expect("delete");

    let failed = submit(&handle, create_command()).await;
    assert_eq!(common::failed(&failed).code.as_str(), "app.account.credential_missing");
}

#[tokio::test]
async fn a_failed_secondary_rebind_does_not_block_vault_creation() {
    let path = common::temp_database_path();
    let inner = Arc::new(
        unifs_provider_mock::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            1,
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
    let credstore = Arc::new(MemoryCredStore::new());
    let (_app, handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    for _ in 0..2 {
        let connected = submit(&handle, connect_command()).await;
        assert!(matches!(common::completed(&connected), CommandResult::AccountConnected { .. }));
    }
    factory.arm();

    let created = submit(&handle, create_command()).await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));
    match query(&handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => assert_eq!(list.accounts.len(), 2),
        other => panic!("unexpected reply {other:?}"),
    }
}

#[tokio::test]
async fn a_failed_credential_commit_leaves_no_partial_vault() {
    let path = common::temp_database_path();
    let factory = Arc::new(
        unifs_provider_mock::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let credstore = Arc::new(FailingStoreCredStore {
        inner: Arc::new(MemoryCredStore::new()),
        fail_store: AtomicBool::new(false),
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
    let bootstrap = unifs_db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    let source = CredentialSlot::oauth_account(bootstrap, account_id);

    credstore.arm();
    let failed = submit(&handle, create_command()).await;
    assert_eq!(common::failed(&failed).code.as_str(), "credstore.unavailable");
    let database = unifs_db::Database::open(&path).unwrap();
    assert_eq!(database.vault_id().unwrap(), None);
    assert_eq!(database.bootstrap_vault_id().unwrap(), Some(bootstrap));
    assert!(credstore.load(&source).unwrap().is_some());

    let created = submit(&handle, create_command()).await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));
}

#[tokio::test]
async fn a_bootstrap_account_restored_from_the_vault_slot_uses_the_vault_credential_updater() {
    let path = common::temp_database_path();
    let inner = Arc::new(
        unifs_provider_mock::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let factory = Arc::new(CapturingFactory {
        inner,
        updates: Mutex::new(Vec::new()),
        fail_restore: AtomicBool::new(false),
    });
    let credstore = Arc::new(MemoryCredStore::new());
    let (_first_app, first_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let connected = submit(&first_handle, connect_command()).await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let bootstrap = unifs_db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    let created = submit(&first_handle, create_command()).await;
    let vault = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => vault_id,
        other => panic!("unexpected result {other:?}"),
    };

    let actual = CredentialSlot::oauth_account(*vault, account_id);
    let stale = CredentialSlot::oauth_account(bootstrap, account_id);
    let bytes = credstore.load(&actual).expect("load").expect("credential");
    credstore.store(&stale, &bytes).expect("restore bootstrap credential");
    credstore.delete(&actual).expect("remove vault credential");
    unifs_db::Database::open(&path).unwrap().set_bootstrap_vault_id(bootstrap).unwrap();
    factory.take_updates();

    let (_second_app, second_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    match query(&second_handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => assert_eq!(list.accounts.len(), 1),
        other => panic!("unexpected reply {other:?}"),
    }

    let updates = factory.take_updates();
    assert_eq!(updates.len(), 1);
    updates[0].update(b"recovered credentials").expect("update");
    let stored = credstore.load(&actual).expect("load").expect("credential");
    assert_eq!(stored.as_bytes(), b"recovered credentials");
    assert!(credstore.load(&stale).expect("load").is_none());
}

#[tokio::test]
async fn a_credential_rotated_during_bootstrap_restore_reaches_the_vault_slot() {
    let path = common::temp_database_path();
    let inner = Arc::new(
        unifs_provider_mock::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let factory = Arc::new(RotatingOnRestoreFactory { inner, rotate: AtomicBool::new(false) });
    let credstore = Arc::new(MemoryCredStore::new());
    let (_first_app, first_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let connected = submit(&first_handle, connect_command()).await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let bootstrap = unifs_db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    let created = submit(&first_handle, create_command()).await;
    let vault = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => vault_id,
        other => panic!("unexpected result {other:?}"),
    };

    let actual = CredentialSlot::oauth_account(*vault, account_id);
    let stale = CredentialSlot::oauth_account(bootstrap, account_id);
    let bytes = credstore.load(&actual).expect("load").expect("credential");
    credstore.store(&stale, &bytes).expect("restore bootstrap credential");
    credstore.delete(&actual).expect("remove vault credential");
    unifs_db::Database::open(&path).unwrap().set_bootstrap_vault_id(bootstrap).unwrap();
    factory.arm();

    let (_second_app, second_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    match query(&second_handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => assert_eq!(list.accounts.len(), 1),
        other => panic!("unexpected reply {other:?}"),
    }
    let stored = credstore.load(&actual).expect("load").expect("credential");
    assert_eq!(stored.as_bytes(), b"rotated during restore");
    assert!(credstore.load(&stale).expect("load").is_none());
}

#[tokio::test]
async fn a_pending_account_survives_a_missing_provider_factory() {
    let path = common::temp_database_path();
    let inner = Arc::new(
        unifs_provider_mock::build_factory(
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
    let bootstrap = unifs_db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    drop(first_handle);
    drop(first_app);

    let (_second_app, _second_handle) =
        build_app(path.clone(), None, Arc::clone(&credstore) as Arc<dyn CredStore>);
    let stored = unifs_db::Database::open(&path).unwrap().accounts().unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].account_id, account_id);
    assert!(credstore
        .load(&CredentialSlot::oauth_account(bootstrap, account_id))
        .unwrap()
        .is_some());

    let (_third_app, third_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    match query(&third_handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => {
            assert_eq!(list.accounts.len(), 1);
            assert_eq!(list.accounts[0].account_id, account_id);
        }
        other => panic!("unexpected reply {other:?}"),
    }
    let created = submit(&third_handle, create_command()).await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));
}

#[tokio::test]
async fn a_pending_account_survives_a_credential_read_fault() {
    let path = common::temp_database_path();
    let clock = Arc::new(build_manual_clock(common::START_MS).expect("clock"));
    let factory = Arc::new(
        unifs_provider_mock::build_factory(
            Arc::clone(&clock) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let credstore = Arc::new(FailingLoadCredStore {
        inner: Arc::new(MemoryCredStore::new()),
        fail_load: AtomicBool::new(false),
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
    let bootstrap = unifs_db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    drop(first_handle);
    drop(first_app);

    credstore.fail_next_load();
    let (_second_app, _second_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let stored = unifs_db::Database::open(&path).unwrap().accounts().unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].account_id, account_id);
    assert!(credstore
        .load(&CredentialSlot::oauth_account(bootstrap, account_id))
        .unwrap()
        .is_some());

    let (_third_app, third_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    match query(&third_handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => assert_eq!(list.accounts.len(), 1),
        other => panic!("unexpected reply {other:?}"),
    }
}

#[tokio::test]
async fn a_credential_read_fault_does_not_orphan_vault_creation() {
    let path = common::temp_database_path();
    let clock = Arc::new(build_manual_clock(common::START_MS).expect("clock"));
    let factory = Arc::new(
        unifs_provider_mock::build_factory(
            Arc::clone(&clock) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let credstore = Arc::new(FailingLoadCredStore {
        inner: Arc::new(MemoryCredStore::new()),
        fail_load: AtomicBool::new(false),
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
    let bootstrap = unifs_db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();

    credstore.fail_next_load();
    let failed = submit(&handle, create_command()).await;
    assert_eq!(common::failed(&failed).code.as_str(), "credstore.unavailable");
    let database = unifs_db::Database::open(&path).unwrap();
    assert_eq!(database.vault_id().unwrap(), None);
    assert_eq!(database.bootstrap_vault_id().unwrap(), Some(bootstrap));
    assert!(credstore
        .load(&CredentialSlot::oauth_account(bootstrap, account_id))
        .unwrap()
        .is_some());

    let created = submit(&handle, create_command()).await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));
}

#[tokio::test]
async fn a_failed_credential_rebind_keeps_the_bootstrap_credential() {
    let path = common::temp_database_path();
    let clock = Arc::new(build_manual_clock(common::START_MS).expect("clock"));
    let inner = Arc::new(
        unifs_provider_mock::build_factory(
            Arc::clone(&clock) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let factory = Arc::new(CapturingFactory {
        inner,
        updates: Mutex::new(Vec::new()),
        fail_restore: AtomicBool::new(false),
    });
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
    let bootstrap = unifs_db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();

    factory.fail_next_restore();
    let failed = submit(&handle, create_command()).await;
    assert_eq!(common::failed(&failed).code.as_str(), "provider.transient");
    let database = unifs_db::Database::open(&path).unwrap();
    assert_eq!(database.vault_id().unwrap(), None);
    assert_eq!(database.bootstrap_vault_id().unwrap(), Some(bootstrap));
    assert!(credstore
        .load(&CredentialSlot::oauth_account(bootstrap, account_id))
        .unwrap()
        .is_some());

    let created = submit(&handle, create_command()).await;
    let vault = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let updates = factory.take_updates();
    let update = updates.last().expect("rebound credential update");
    update.update(b"rebound credentials").expect("update");
    let actual = CredentialSlot::oauth_account(vault, account_id);
    assert_eq!(credstore.load(&actual).unwrap().unwrap().as_bytes(), b"rebound credentials");
    assert!(credstore
        .load(&CredentialSlot::oauth_account(bootstrap, account_id))
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn a_credential_rotated_during_upload_reaches_the_vault_slot() {
    let path = common::temp_database_path();
    let clock = Arc::new(build_manual_clock(common::START_MS).expect("clock"));
    let inner = Arc::new(
        unifs_provider_mock::build_factory(
            Arc::clone(&clock) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let factory = Arc::new(RotatingFactory { inner, update: Mutex::new(None) });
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
    let bootstrap = unifs_db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();

    let created = submit(&handle, create_command()).await;
    let vault = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let actual = CredentialSlot::oauth_account(vault, account_id);
    assert_eq!(credstore.load(&actual).unwrap().unwrap().as_bytes(), b"rotated during upload");
    assert!(credstore
        .load(&CredentialSlot::oauth_account(bootstrap, account_id))
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn a_failed_second_credential_commit_keeps_both_bootstrap_credentials() {
    let path = common::temp_database_path();
    let factory = Arc::new(
        unifs_provider_mock::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let credstore = Arc::new(FailNthStoreCredStore::new(Arc::new(MemoryCredStore::new())));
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
    let bootstrap = unifs_db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    let sources: Vec<_> = account_ids
        .iter()
        .map(|account_id| CredentialSlot::oauth_account(bootstrap, *account_id))
        .collect();

    credstore.arm(1);
    let failed = submit(&handle, create_command()).await;
    assert_eq!(common::failed(&failed).code.as_str(), "credstore.unavailable");
    let database = unifs_db::Database::open(&path).unwrap();
    assert_eq!(database.vault_id().unwrap(), None);
    assert_eq!(database.bootstrap_vault_id().unwrap(), Some(bootstrap));
    for source in &sources {
        assert!(credstore.load(source).unwrap().is_some(), "source {source:?} was lost");
    }

    credstore.disarm();
    let created = submit(&handle, create_command()).await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));
}

#[tokio::test]
async fn a_failure_after_credential_migration_keeps_the_bootstrap_credential() {
    let path = common::temp_database_path();
    let inner = Arc::new(
        unifs_provider_mock::build_factory(
            Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let factory = Arc::new(FailEnsureLocationFactory::new(inner));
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
    let bootstrap = unifs_db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    let source = CredentialSlot::oauth_account(bootstrap, account_id);

    factory.arm();
    let failed = submit(&handle, create_command()).await;
    assert_eq!(common::failed(&failed).code.as_str(), "provider.transient");
    let database = unifs_db::Database::open(&path).unwrap();
    assert_eq!(database.vault_id().unwrap(), None);
    assert_eq!(database.bootstrap_vault_id().unwrap(), Some(bootstrap));
    assert!(credstore.load(&source).unwrap().is_some());
    let oauth_keys: Vec<_> = credstore
        .logical_keys()
        .unwrap()
        .into_iter()
        .filter(|key| key.contains("/oauth/"))
        .collect();
    assert_eq!(oauth_keys, vec![source.logical_key()]);

    let created = submit(&handle, create_command()).await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));
}

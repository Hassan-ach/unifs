use super::{build_app, connect_command, create_command, query, reconnect_command, submit};

use super::*;

#[tokio::test]
async fn a_failed_secondary_rebind_does_not_block_vault_creation() {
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
        provider_local::build_factory(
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
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    let source = CredentialSlot::oauth_account(bootstrap, account_id);

    credstore.arm();
    let failed = submit(&handle, create_command()).await;
    assert_eq!(common::failed(&failed).code.as_str(), "credstore.unavailable");
    let database = db::Database::open(&path).unwrap();
    assert_eq!(database.vault_id().unwrap(), None);
    assert_eq!(database.bootstrap_vault_id().unwrap(), Some(bootstrap));
    assert!(credstore.load(&source).unwrap().is_some());

    let created = submit(&handle, create_command()).await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));
}
#[tokio::test]
async fn a_credential_read_fault_does_not_orphan_vault_creation() {
    let path = common::temp_database_path();
    let clock = Arc::new(build_manual_clock(common::START_MS).expect("clock"));
    let factory = Arc::new(
        provider_local::build_factory(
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
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();

    credstore.fail_next_load();
    let failed = submit(&handle, create_command()).await;
    assert_eq!(common::failed(&failed).code.as_str(), "credstore.unavailable");
    let database = db::Database::open(&path).unwrap();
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
        provider_local::build_factory(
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
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();

    factory.fail_next_restore();
    let failed = submit(&handle, create_command()).await;
    assert_eq!(common::failed(&failed).code.as_str(), "provider.transient");
    let database = db::Database::open(&path).unwrap();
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
async fn a_failed_second_credential_commit_keeps_both_bootstrap_credentials() {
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
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    let sources: Vec<_> = account_ids
        .iter()
        .map(|account_id| CredentialSlot::oauth_account(bootstrap, *account_id))
        .collect();

    credstore.arm(1);
    let failed = submit(&handle, create_command()).await;
    assert_eq!(common::failed(&failed).code.as_str(), "credstore.unavailable");
    let database = db::Database::open(&path).unwrap();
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
        provider_local::build_factory(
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
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    let source = CredentialSlot::oauth_account(bootstrap, account_id);

    factory.arm();
    let failed = submit(&handle, create_command()).await;
    assert_eq!(common::failed(&failed).code.as_str(), "provider.transient");
    let database = db::Database::open(&path).unwrap();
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

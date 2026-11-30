use super::{build_app, connect_command, create_command, query, reconnect_command, submit};

use super::*;

#[tokio::test]
async fn a_transient_pending_restore_fault_keeps_the_account() {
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
        provider_local::build_factory(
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
    credstore.delete(&CredentialSlot::oauth_account(bootstrap, account_id)).expect("delete");

    let failed = submit(&handle, create_command()).await;
    assert_eq!(common::failed(&failed).code.as_str(), "app.account.credential_missing");
}
#[tokio::test]
async fn a_pending_account_survives_a_missing_provider_factory() {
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
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    drop(first_handle);
    drop(first_app);

    let (_second_app, _second_handle) =
        build_app(path.clone(), None, Arc::clone(&credstore) as Arc<dyn CredStore>);
    let stored = db::Database::open(&path).unwrap().accounts().unwrap();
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
    drop(first_handle);
    drop(first_app);

    credstore.fail_next_load();
    let (_second_app, _second_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let stored = db::Database::open(&path).unwrap().accounts().unwrap();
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

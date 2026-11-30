use super::{build_app, connect_command, create_command, query, reconnect_command, submit};

use super::*;

#[tokio::test]
async fn a_transient_vault_restore_fault_does_not_clobber_the_vault_credential() {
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
    let factory = Arc::new(FailingRestoreFactory { inner, fail_restore: AtomicBool::new(false) });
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
    let created = submit(&first_handle, create_command()).await;
    let vault = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let actual = CredentialSlot::oauth_account(vault, account_id);
    let stale = CredentialSlot::oauth_account(bootstrap, account_id);
    let original = credstore.load(&actual).unwrap().unwrap();
    credstore.store(&stale, &SecretBytes::new(b"stale bootstrap".to_vec())).unwrap();
    db::Database::open(&path).unwrap().set_bootstrap_vault_id(bootstrap).unwrap();
    drop(first_handle);
    drop(first_app);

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
    let stored = credstore.load(&actual).unwrap().expect("vault credential survived");
    assert_eq!(stored.as_bytes(), original.as_bytes());
}
#[tokio::test]
async fn a_missing_credential_after_restart_keeps_the_account_reconnectable() {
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
    let connected = submit(&first_handle, connect_command()).await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    credstore.delete(&CredentialSlot::oauth_account(bootstrap, account_id)).unwrap();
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
    let failed = submit(&second_handle, create_command()).await;
    assert_eq!(common::failed(&failed).code.as_str(), "app.account.credential_missing");
    let reconnected = submit(&second_handle, reconnect_command(account_id)).await;
    assert!(matches!(common::completed(&reconnected), CommandResult::AccountConnected { .. }));
    match query(&second_handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => assert_eq!(list.accounts.len(), 1),
        other => panic!("unexpected reply {other:?}"),
    }
}
#[tokio::test]
async fn one_bad_deferred_account_does_not_block_vault_creation_for_the_good_account() {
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
    let credstore = Arc::new(MemoryCredStore::new());

    let (_first_app, first_handle) = build_app(
        path.clone(),
        Arc::clone(&inner) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let good = submit(&first_handle, connect_command()).await;
    let good_id = match common::completed(&good) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let bad = submit(&first_handle, connect_command()).await;
    let bad_id = match common::completed(&bad) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    credstore.delete(&CredentialSlot::oauth_account(bootstrap, bad_id)).unwrap();

    let deferring = Arc::new(FailFirstRestoresFactory::new(Arc::clone(&inner), 1));
    let (_second_app, second_handle) = build_app(
        path.clone(),
        deferring as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let created = submit(&second_handle, create_command()).await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));
    let vault = db::Database::open(&path).unwrap().vault_id().unwrap().unwrap();
    assert!(credstore.load(&CredentialSlot::oauth_account(vault, good_id)).unwrap().is_some());
    assert!(credstore.load(&CredentialSlot::oauth_account(vault, bad_id)).unwrap().is_none());
    let reconnected = submit(&second_handle, reconnect_command(bad_id)).await;
    assert!(matches!(common::completed(&reconnected), CommandResult::AccountConnected { .. }));
}
#[tokio::test]
async fn a_deferred_account_can_be_reconnected_after_another_account_creates_the_vault() {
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

    let (_first_app, first_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    submit(&first_handle, connect_command()).await;
    let secondary = submit(&first_handle, connect_command()).await;
    let secondary_id = match common::completed(&secondary) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    let secondary_record = db::Database::open(&path)
        .unwrap()
        .account(secondary_id)
        .unwrap()
        .expect("secondary record");
    credstore
        .delete(&CredentialSlot::oauth_account(bootstrap, secondary_id))
        .expect("delete secondary credential");

    let (_second_app, second_handle) = build_app(
        path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let created = submit(&second_handle, create_command()).await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));
    let after = db::Database::open(&path)
        .unwrap()
        .account(secondary_id)
        .unwrap()
        .expect("deferred account survives vault creation");
    assert_eq!(after.account_id, secondary_record.account_id);

    let reconnected = submit(&second_handle, reconnect_command(secondary_id)).await;
    assert!(matches!(common::completed(&reconnected), CommandResult::AccountConnected { .. }));
    let vault = db::Database::open(&path).unwrap().vault_id().unwrap().unwrap();
    assert!(credstore
        .load(&CredentialSlot::oauth_account(vault, secondary_id))
        .expect("load")
        .is_some());
}

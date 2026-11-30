use super::{build_app, connect_command, create_command, query, reconnect_command, submit};

use super::*;

#[tokio::test]
async fn a_rotated_credential_still_updates_the_vault_slot_after_creation() {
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
    assert_eq!(db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap(), None);
}
#[tokio::test]
async fn a_bootstrap_account_restored_from_the_vault_slot_uses_the_vault_credential_updater() {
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
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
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
    db::Database::open(&path).unwrap().set_bootstrap_vault_id(bootstrap).unwrap();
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
        provider_local::build_factory(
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
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();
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
    db::Database::open(&path).unwrap().set_bootstrap_vault_id(bootstrap).unwrap();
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
async fn a_credential_rotated_during_upload_reaches_the_vault_slot() {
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
    let bootstrap = db::Database::open(&path).unwrap().bootstrap_vault_id().unwrap().unwrap();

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

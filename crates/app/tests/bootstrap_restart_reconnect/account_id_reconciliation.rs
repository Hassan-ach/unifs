use super::{build_app, connect_command, create_command, query, submit};

use super::*;

fn root_id() -> types::NodeId {
    types::NodeId::from_uuid(Uuid::nil())
}

#[tokio::test]
async fn unlocking_after_a_fresh_database_reconnect_reconciles_the_account_id() {
    let first_path = common::temp_database_path();
    let second_path = common::temp_database_path();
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
        first_path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
    );
    let connected = submit(&first_handle, connect_command()).await;
    let snapshot_account = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let created = submit(&first_handle, create_command()).await;
    let vault = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    drop(first_handle);
    drop(first_app);
    credstore.delete(&CredentialSlot::oauth_account(vault, snapshot_account)).unwrap();

    let (second_app, second_handle) = build_app_with_seed(
        second_path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
        7,
    );
    let reconnected = submit(&second_handle, connect_command()).await;
    let reconnected_account = match common::completed(&reconnected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    assert_ne!(reconnected_account, snapshot_account);
    let bootstrap =
        db::Database::open(&second_path).unwrap().bootstrap_vault_id().unwrap().unwrap();
    let source = CredentialSlot::oauth_account(bootstrap, reconnected_account);
    assert!(credstore.load(&source).unwrap().is_some());

    let unlocked = submit(
        &second_handle,
        Command::UnlockVault { password: SecretString::new(common::PASSWORD) },
    )
    .await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));

    match query(&second_handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => {
            assert_eq!(list.accounts.len(), 1);
            let account = &list.accounts[0];
            assert_eq!(account.account_id, snapshot_account);
            assert_eq!(account.role, types::AccountRole::Master);
            assert_eq!(account.status, types::AccountStatus::Active);
        }
        other => panic!("unexpected reply {other:?}"),
    }
    assert!(
        credstore.load(&CredentialSlot::oauth_account(vault, snapshot_account)).unwrap().is_some(),
        "the snapshot account must own the migrated credential"
    );
    assert!(
        credstore.load(&source).unwrap().is_none(),
        "the pending bootstrap credential must be cleared after the rebind"
    );

    let folder = submit(
        &second_handle,
        Command::CreateFolder { parent_id: root_id(), name: "After unlock".to_owned() },
    )
    .await;
    assert!(matches!(common::completed(&folder), CommandResult::FolderCreated { .. }));

    drop(second_handle);
    drop(second_app);
    let (_third_app, third_handle) = build_app_with_seed(
        second_path.clone(),
        Arc::clone(&factory) as Arc<dyn ProviderFactory>,
        Arc::clone(&credstore) as Arc<dyn CredStore>,
        7,
    );
    let restarted = submit(
        &third_handle,
        Command::CreateFolder { parent_id: root_id(), name: "After restart".to_owned() },
    )
    .await;
    assert!(matches!(common::completed(&restarted), CommandResult::FolderCreated { .. }));
}

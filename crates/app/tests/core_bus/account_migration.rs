use super::*;

#[tokio::test]
async fn removing_a_secondary_migrates_its_parts_and_deletes_the_old_objects() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    let (vault_id, ids) = three_account_setup(&harness, &path).await;
    let master_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[0])).unwrap().unwrap();
    let secondary_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[1])).unwrap().unwrap();
    harness
        .factory
        .set_quota(
            master_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 10_000, used_bytes: 0 },
        )
        .unwrap();
    harness
        .factory
        .set_quota(
            secondary_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 50, used_bytes: 0 },
        )
        .unwrap();
    harness.files.put("/in/migrate.txt", b"migrate this small file");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/migrate.txt")],
            encryption: None,
        })
        .await;
    let file = match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    {
        let database = db::Database::open(&path).unwrap();
        let parts = database.parts(file).unwrap();
        assert_eq!(parts[0].account_id, ids[1]);
    }
    let removed = harness.submit_and_wait(Command::RemoveAccount { account_id: ids[1] }).await;
    assert!(matches!(common::completed(&removed), CommandResult::AccountRemoved { .. }));
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(accounts.len(), 2);
    let again = harness.submit_and_wait(Command::RemoveAccount { account_id: ids[1] }).await;
    assert_eq!(common::failed(&again).code.as_str(), "app.account.not_found");
    let download = harness
        .submit_and_wait(Command::DownloadFile {
            file_id: file,
            destination: PathBuf::from("/out/migrate.txt"),
        })
        .await;
    assert!(matches!(common::completed(&download), CommandResult::DownloadCompleted { .. }));
    assert_eq!(
        harness.files.get("/out/migrate.txt").as_deref(),
        Some(b"migrate this small file".as_slice())
    );
    {
        let database = db::Database::open(&path).unwrap();
        let parts = database.parts(file).unwrap();
        assert!(parts.iter().all(|part| part.account_id != ids[1]));
    }
}
#[tokio::test]
async fn removing_a_secondary_refuses_to_migrate_a_corrupted_part() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    let (vault_id, ids) = three_account_setup(&harness, &path).await;
    let master_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[0])).unwrap().unwrap();
    let secondary_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[1])).unwrap().unwrap();
    harness
        .factory
        .set_quota(
            master_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 10_000, used_bytes: 0 },
        )
        .unwrap();
    harness
        .factory
        .set_quota(
            secondary_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 50, used_bytes: 0 },
        )
        .unwrap();
    harness.files.put("/in/corrupt.txt", b"corrupt this file before migration");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/corrupt.txt")],
            encryption: None,
        })
        .await;
    let file = match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    let object_id = {
        let database = db::Database::open(&path).unwrap();
        let parts = database.parts(file).unwrap();
        assert_eq!(parts[0].account_id, ids[1]);
        parts[0].provider_object_id.clone()
    };
    harness
        .factory
        .modify_object(
            secondary_credentials.as_bytes(),
            &object_id,
            b"corrupt this file BEFORE migration",
        )
        .unwrap();

    let removed = harness.submit_and_wait(Command::RemoveAccount { account_id: ids[1] }).await;
    assert_eq!(common::failed(&removed).kind, types::ErrorKind::Integrity);
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(accounts.len(), 3);
}
#[tokio::test]
async fn removing_a_secondary_reports_insufficient_space_without_touching_it() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at_quiet(path.clone());
    let (vault_id, ids) = three_account_setup(&harness, &path).await;
    let secondary_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[1])).unwrap().unwrap();
    harness
        .factory
        .set_quota(
            secondary_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 50, used_bytes: 0 },
        )
        .unwrap();
    harness.files.put("/in/stuck.txt", b"stuck on the secondary");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/stuck.txt")],
            encryption: None,
        })
        .await;
    assert!(matches!(common::completed(&upload), CommandResult::UploadCompleted { .. }));
    let placed_on_removed = db::Database::open(&path)
        .unwrap()
        .projection()
        .unwrap()
        .parts
        .iter()
        .any(|part| part.account_id == ids[1]);
    assert!(placed_on_removed, "the scenario requires the uploaded part on the removed account");
    for (index, total) in [(0usize, 1u64), (2usize, 1u64)] {
        let credentials = harness
            .credstore
            .load(&CredentialSlot::oauth_account(vault_id, ids[index]))
            .unwrap()
            .unwrap();
        harness
            .factory
            .set_quota(
                credentials.as_bytes(),
                QuotaState::Finite { total_bytes: total, used_bytes: 0 },
            )
            .unwrap();
    }
    let removed = harness.submit_and_wait(Command::RemoveAccount { account_id: ids[1] }).await;
    let error = common::failed(&removed);
    assert_eq!(error.code.as_str(), "storage.placement.insufficient_space");
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(accounts.len(), 3);
}
#[tokio::test]
async fn removing_the_master_moves_the_vault_and_roles_to_the_next_account() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    let (vault_id, ids) = three_account_setup(&harness, &path).await;
    let master_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[0])).unwrap().unwrap();
    let secondary_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[1])).unwrap().unwrap();
    harness
        .factory
        .set_quota(
            master_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 10_000, used_bytes: 0 },
        )
        .unwrap();
    harness
        .factory
        .set_quota(
            secondary_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 50, used_bytes: 0 },
        )
        .unwrap();
    harness.files.put("/in/master-move.txt", b"survives the master move");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/master-move.txt")],
            encryption: None,
        })
        .await;
    let file = match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness
        .factory
        .set_quota(
            secondary_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .unwrap();
    let removed = harness.submit_and_wait(Command::RemoveAccount { account_id: ids[0] }).await;
    assert!(matches!(common::completed(&removed), CommandResult::AccountRemoved { .. }));
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(accounts.len(), 2);
    let master =
        accounts.iter().find(|account| account.role == types::AccountRole::Master).unwrap();
    assert_eq!(master.account_id, ids[1]);
    let again = harness.submit_and_wait(Command::RemoveAccount { account_id: ids[0] }).await;
    assert_eq!(common::failed(&again).code.as_str(), "app.account.not_found");
    let unlocked = harness.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    let download = harness
        .submit_and_wait(Command::DownloadFile {
            file_id: file,
            destination: PathBuf::from("/out/master-move.txt"),
        })
        .await;
    assert!(matches!(common::completed(&download), CommandResult::DownloadCompleted { .. }));
    assert_eq!(
        harness.files.get("/out/master-move.txt").as_deref(),
        Some(b"survives the master move".as_slice())
    );
}
#[tokio::test]
async fn removing_the_master_recopies_a_corrupted_same_size_vault_object() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    let (vault_id, ids) = three_account_setup(&harness, &path).await;
    let master_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[0])).unwrap().unwrap();
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let target_id = accounts
        .iter()
        .filter(|account| account.account_id != ids[0])
        .filter(|account| account.status == types::AccountStatus::Active)
        .map(|account| account.account_id)
        .min()
        .expect("a master move target");
    let target_credentials = harness
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, target_id))
        .unwrap()
        .unwrap();
    let master_provider = harness.factory.restore(master_credentials.as_bytes()).unwrap();
    let target_provider = harness.factory.restore(target_credentials.as_bytes()).unwrap();
    let master_vault = master_provider.ensure_location(LocationKind::Vault).await.unwrap();
    let target_vault = target_provider.ensure_location(LocationKind::Vault).await.unwrap();
    let page = master_provider
        .list_page(
            &master_vault,
            &provider_api::PageRequest { page_size: 1000, page_token: None },
            &CancelFlag::new(),
        )
        .await
        .unwrap();
    let source = page
        .items
        .into_iter()
        .filter(|object| object.size > 0 && object.checksum.is_some())
        .min_by_key(|object| object.name.clone())
        .expect("a non-empty vault object");
    let source_bytes = object_bytes(&*master_provider, &source).await;
    let name = provider_api::ObjectName::from_bytes(&source.name).unwrap();
    for stored in target_provider.find_by_name(&target_vault, &name).await.unwrap() {
        let id = types::ProviderObjectId::parse_bytes(&stored.provider_object_id).unwrap();
        target_provider.delete_object(&id).await.unwrap();
    }
    let corrupted: Vec<u8> = source_bytes.iter().map(|byte| byte ^ 0xff).collect();
    sync::upload_object(
        &*target_provider,
        &target_vault,
        &name,
        &corrupted,
        &provider_api::MimeType::from_bytes(b"application/octet-stream").unwrap(),
        &CancelFlag::new(),
    )
    .await
    .unwrap();
    let placed = target_provider.find_by_name(&target_vault, &name).await.unwrap();
    assert_eq!(placed.len(), 1);
    assert_eq!(object_bytes(&*target_provider, &placed[0]).await, corrupted);

    let removed = harness.submit_and_wait(Command::RemoveAccount { account_id: ids[0] }).await;
    assert!(matches!(common::completed(&removed), CommandResult::AccountRemoved { .. }));

    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let master =
        accounts.iter().find(|account| account.role == types::AccountRole::Master).unwrap();
    assert_eq!(master.account_id, target_id);
    let repaired = target_provider.find_by_name(&target_vault, &name).await.unwrap();
    assert_eq!(repaired.len(), 1);
    assert_eq!(object_bytes(&*target_provider, &repaired[0]).await, source_bytes);
}

async fn object_bytes(
    provider: &dyn provider_api::StorageProvider,
    object: &provider_api::ObjectInfo,
) -> Vec<u8> {
    let id = types::ProviderObjectId::parse_bytes(&object.provider_object_id).unwrap();
    let mut body = provider.open_download(&id, None).await.unwrap();
    let mut bytes = Vec::new();
    loop {
        let chunk = body.read_chunk(8 * 1024 * 1024, &CancelFlag::new()).await.unwrap();
        if chunk.is_empty() {
            return bytes;
        }
        bytes.extend_from_slice(&chunk);
    }
}

#[tokio::test]
async fn removing_the_only_master_reports_master_move_unavailable() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let _ = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let removed = harness
        .submit_and_wait(Command::RemoveAccount { account_id: accounts[0].account_id })
        .await;
    assert_eq!(common::failed(&removed).code.as_str(), "app.account.master_move_unavailable");
}
#[tokio::test]
async fn removing_a_master_that_holds_parts_is_refused_without_deleting_them() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 1);
    let (vault_id, ids) = three_account_setup(&harness, &path).await;
    for (index, id) in ids.iter().enumerate() {
        let credentials =
            harness.credstore.load(&CredentialSlot::oauth_account(vault_id, *id)).unwrap().unwrap();
        let quota = if index == 0 {
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 }
        } else {
            QuotaState::Finite { total_bytes: 10, used_bytes: 0 }
        };
        harness.factory.set_quota(credentials.as_bytes(), quota).unwrap();
    }
    harness.files.put("/in/master-part.txt", b"a part that lives on the master");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/master-part.txt")],
            encryption: None,
        })
        .await;
    let file = match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    {
        let database = db::Database::open(&path).unwrap();
        let parts = database.parts(file).unwrap();
        assert_eq!(parts[0].account_id, ids[0]);
    }
    let removed = harness.submit_and_wait(Command::RemoveAccount { account_id: ids[0] }).await;
    assert_eq!(common::failed(&removed).code.as_str(), "app.account.master_move_unavailable");
    let download = harness
        .submit_and_wait(Command::DownloadFile {
            file_id: file,
            destination: PathBuf::from("/out/master-part.txt"),
        })
        .await;
    assert!(matches!(common::completed(&download), CommandResult::DownloadCompleted { .. }));
    assert_eq!(
        harness.files.get("/out/master-part.txt").as_deref(),
        Some(b"a part that lives on the master".as_slice())
    );
}
#[tokio::test]
async fn the_backup_account_receives_vault_and_recovery_objects() {
    let harness = common::build_harness_quiet();
    let first = harness.submit_and_wait(connect_command()).await;
    let master = match common::completed(&first) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let second = harness.submit_and_wait(connect_command()).await;
    let backup = match common::completed(&second) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(
        accounts.iter().find(|account| account.account_id == backup).unwrap().role,
        types::AccountRole::Backup
    );
    let master_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, master)).unwrap().unwrap();
    let backup_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, backup)).unwrap().unwrap();
    let master_provider = harness.factory.restore(master_credentials.as_bytes()).unwrap();
    let backup_provider = harness.factory.restore(backup_credentials.as_bytes()).unwrap();
    let master_vault = master_provider.ensure_location(LocationKind::Vault).await.unwrap();
    let backup_vault = backup_provider.ensure_location(LocationKind::Vault).await.unwrap();
    let master_recovery = master_provider.ensure_location(LocationKind::Recovery).await.unwrap();
    let backup_recovery = backup_provider.ensure_location(LocationKind::Recovery).await.unwrap();
    let request = provider_api::PageRequest { page_size: 1000, page_token: None };
    let cancel = CancelFlag::new();
    let master_objects = master_provider.list_page(&master_vault, &request, &cancel).await.unwrap();
    let backup_objects = backup_provider.list_page(&backup_vault, &request, &cancel).await.unwrap();
    assert_eq!(master_objects.items.len(), backup_objects.items.len());
    let master_copies =
        master_provider.list_page(&master_recovery, &request, &cancel).await.unwrap();
    let backup_copies =
        backup_provider.list_page(&backup_recovery, &request, &cancel).await.unwrap();
    assert_eq!(master_copies.items.len(), 5);
    assert_eq!(backup_copies.items.len(), 5);
}
#[tokio::test]
async fn compaction_folds_the_change_log_after_the_record_trigger() {
    let config = build_config([
        ("sync.poll_interval", ConfigValue::U64(20)),
        ("transport.max_retries", ConfigValue::U32(1)),
        ("transport.piece_size", ConfigValue::U32(1)),
        ("placement.headroom", ConfigValue::U64(0)),
        ("argon2.memory_kib", ConfigValue::U32(19_456)),
        ("argon2.iterations", ConfigValue::U32(2)),
        ("argon2.parallelism", ConfigValue::U32(1)),
        ("compaction.max_records", ConfigValue::U32(1)),
        ("compaction.max_age", ConfigValue::U64(86_400_000)),
        ("compaction.keep_snapshots", ConfigValue::U32(3)),
    ])
    .unwrap();
    let harness = common::build_harness_with_config(config);
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.files.put("/in/compaction.txt", b"compact me");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/compaction.txt")],
            encryption: None,
        })
        .await;
    assert!(matches!(common::completed(&upload), CommandResult::UploadCompleted { .. }));
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let credentials = harness
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, accounts[0].account_id))
        .unwrap()
        .unwrap();
    let provider = harness.factory.restore(credentials.as_bytes()).unwrap();
    let vault = provider.ensure_location(LocationKind::Vault).await.unwrap();
    let request = provider_api::PageRequest { page_size: 1000, page_token: None };
    let objects = provider.list_page(&vault, &request, &CancelFlag::new()).await.unwrap();
    let changes = objects
        .items
        .iter()
        .filter(|object| {
            std::str::from_utf8(&object.name)
                .map(|name| name.starts_with("change-"))
                .unwrap_or(false)
        })
        .count();
    let snapshots = objects
        .items
        .iter()
        .filter(|object| {
            std::str::from_utf8(&object.name)
                .map(|name| name.starts_with("snapshot-"))
                .unwrap_or(false)
        })
        .count();
    assert_eq!(changes, 0);
    assert!(snapshots >= 1);
}
#[tokio::test]
async fn a_failed_backup_mirror_sets_the_behind_status_without_failing_the_commit() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    let second = harness.submit_and_wait(connect_command()).await;
    let backup = match common::completed(&second) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, backup)).unwrap().unwrap();
    harness
        .factory
        .set_quota(credentials.as_bytes(), QuotaState::Finite { total_bytes: 1, used_bytes: 0 })
        .unwrap();
    harness.files.put("/in/backup-behind.txt", b"master keeps working");
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from("/in/backup-behind.txt")],
            encryption: None,
        })
        .await;
    assert!(matches!(common::completed(&upload), CommandResult::UploadCompleted { .. }));
    assert!(harness.app.backup_behind().await);
}
#[tokio::test]
async fn a_stale_recovery_copy_is_refused_before_the_envelope_changes() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let (vault_id, old_keys) = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, recovery_keys, .. } => {
            (*vault_id, recovery_keys.clone().unwrap())
        }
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
    let provider = harness.factory.restore(credentials.as_bytes()).unwrap();
    let recovery_location = provider.ensure_location(LocationKind::Recovery).await.unwrap();
    let old_key_text = old_keys.keys()[0].expose_secret().to_owned();
    let old_key = crypto::RecoveryKey::parse(&old_key_text).unwrap();
    let lookup = crypto::derive_recovery_lookup(&old_key).unwrap();
    let old_name = provider_api::ObjectName::from_bytes(lookup.to_lower_hex().as_bytes()).unwrap();
    let old_objects = provider.find_by_name(&recovery_location, &old_name).await.unwrap();
    let old_object = old_objects[0].clone();
    let mut body = provider
        .open_download(
            &types::ProviderObjectId::parse_bytes(&old_object.provider_object_id).unwrap(),
            None,
        )
        .await
        .unwrap();
    let mut old_copy = Vec::new();
    loop {
        let chunk = body.read_chunk(8 * 1024 * 1024, &CancelFlag::new()).await.unwrap();
        if chunk.is_empty() {
            break;
        }
        old_copy.extend_from_slice(&chunk);
    }
    let rotated = harness
        .submit_and_wait(Command::RotateVaultKey { password: SecretString::new(common::PASSWORD) })
        .await;
    let rotated_revision = match common::completed(&rotated) {
        CommandResult::VaultKeyRotated { envelope_revision, .. } => *envelope_revision,
        other => panic!("unexpected result {other:?}"),
    };
    sync::upload_object(
        &*provider,
        &recovery_location,
        &old_name,
        &old_copy,
        &provider_api::MimeType::from_bytes(b"application/octet-stream").unwrap(),
        &CancelFlag::new(),
    )
    .await
    .unwrap();
    let stale = harness
        .submit_and_wait(Command::UnlockWithRecoveryKey {
            recovery_key: SecretString::new(old_key_text),
            new_password: SecretString::new(common::NEW_PASSWORD),
        })
        .await;
    assert_eq!(common::failed(&stale).code.as_str(), "app.recovery.copy_stale");
    let unlocked = harness.submit_and_wait(unlock_command(common::PASSWORD)).await;
    match common::completed(&unlocked) {
        CommandResult::VaultUnlocked { envelope_revision, .. } => {
            assert_eq!(*envelope_revision, rotated_revision);
        }
        other => panic!("unexpected result {other:?}"),
    }
}
#[tokio::test]
async fn rotation_deletes_the_old_snapshot_with_the_same_name() {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness
        .submit_and_wait(Command::RotateVaultKey { password: SecretString::new(common::PASSWORD) })
        .await;
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let credentials = harness
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, accounts[0].account_id))
        .unwrap()
        .unwrap();
    let provider = harness.factory.restore(credentials.as_bytes()).unwrap();
    let vault = provider.ensure_location(LocationKind::Vault).await.unwrap();
    let page = provider
        .list_page(
            &vault,
            &provider_api::PageRequest { page_size: 1000, page_token: None },
            &CancelFlag::new(),
        )
        .await
        .unwrap();
    let snapshots = page
        .items
        .iter()
        .filter(|object| {
            std::str::from_utf8(&object.name)
                .map(|name| name.starts_with("snapshot-"))
                .unwrap_or(false)
        })
        .count();
    assert_eq!(snapshots, 1);
}
#[tokio::test]
async fn a_pending_password_change_resumes_from_its_persisted_journal() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at(path.clone(), 0);
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    let request_id = RequestId::from_uuid(Uuid::new_v4());
    let payload = app::encode_key_journal_payload("started", &[]).unwrap();
    let now = Timestamp { unix_ms: common::START_MS + 30 };
    {
        let mut database = db::Database::open(&path).unwrap();
        database
            .append_journal(request_id, db::JournalKind::PasswordChange, &payload, now)
            .unwrap();
    }
    let result = harness
        .app
        .resume_password_change(
            &SecretString::new(common::PASSWORD),
            &SecretString::new(common::NEW_PASSWORD),
        )
        .await
        .unwrap();
    assert!(matches!(result, CommandResult::PasswordChanged { .. }));
    let unlocked = harness.submit_and_wait(unlock_command(common::NEW_PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    let database = db::Database::open(&path).unwrap();
    let entry = database.journal_entry(request_id).unwrap().unwrap();
    assert_eq!(entry.state, db::JournalState::Applied);
}

async fn migration_ready(
    path: &std::path::Path,
    file_path: &str,
    bytes: &[u8],
) -> (common::Harness, Vec<types::AccountId>, NodeId, credstore::SecretBytes) {
    let harness = common::build_harness_at_quiet(path.to_path_buf());
    let (vault_id, ids) = three_account_setup(&harness, path).await;
    let master_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[0])).unwrap().unwrap();
    let secondary_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[1])).unwrap().unwrap();
    harness
        .factory
        .set_quota(
            master_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 10_000, used_bytes: 0 },
        )
        .unwrap();
    harness
        .factory
        .set_quota(
            secondary_credentials.as_bytes(),
            QuotaState::Finite { total_bytes: 50, used_bytes: 0 },
        )
        .unwrap();
    harness.files.put(file_path, bytes);
    let upload = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: root_id(),
            paths: vec![PathBuf::from(file_path)],
            encryption: None,
        })
        .await;
    let file = match common::completed(&upload) {
        CommandResult::UploadCompleted { files } => files[0].node_id,
        other => panic!("unexpected result {other:?}"),
    };
    {
        let database = db::Database::open(path).unwrap();
        assert_eq!(database.parts(file).unwrap()[0].account_id, ids[1]);
    }
    (harness, ids, file, master_credentials)
}

#[tokio::test]
async fn a_commit_failure_with_the_record_present_keeps_the_migrated_parts() {
    let path = common::temp_database_path();
    let (harness, ids, file, master_credentials) =
        migration_ready(&path, "/in/committed.txt", b"commit this small file").await;
    harness
        .factory
        .arm_failure(
            master_credentials.as_bytes(),
            "open_download",
            "provider.download.not_found",
            None,
        )
        .unwrap();
    let removed = harness.submit_and_wait(Command::RemoveAccount { account_id: ids[1] }).await;
    assert!(matches!(common::completed(&removed), CommandResult::AccountRemoved { .. }));
    let download = harness
        .submit_and_wait(Command::DownloadFile {
            file_id: file,
            destination: PathBuf::from("/out/committed.txt"),
        })
        .await;
    assert!(matches!(common::completed(&download), CommandResult::DownloadCompleted { .. }));
    assert_eq!(
        harness.files.get("/out/committed.txt").as_deref(),
        Some(b"commit this small file".as_slice())
    );
    let database = db::Database::open(&path).unwrap();
    assert!(database.parts(file).unwrap().iter().all(|part| part.account_id != ids[1]));
    assert!(database.reservations().unwrap().is_empty());
    assert!(database
        .journal_entries(Some(db::JournalKind::Migration))
        .unwrap()
        .iter()
        .all(|entry| entry.state == db::JournalState::Applied));
}

#[tokio::test]
async fn a_commit_failure_without_the_record_rolls_back_the_migration() {
    let path = common::temp_database_path();
    let (harness, ids, file, master_credentials) =
        migration_ready(&path, "/in/uncommitted.txt", b"never commit this file").await;
    harness
        .factory
        .arm_failure_after(
            master_credentials.as_bytes(),
            "begin_upload",
            "provider.object_name.invalid",
            None,
            1,
        )
        .unwrap();
    let removed = harness.submit_and_wait(Command::RemoveAccount { account_id: ids[1] }).await;
    assert_eq!(common::failed(&removed).code.as_str(), "provider.object_name.invalid");
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    assert_eq!(accounts.len(), 3);
    let database = db::Database::open(&path).unwrap();
    assert!(database.parts(file).unwrap().iter().all(|part| part.account_id == ids[1]));
    assert!(database.reservations().unwrap().is_empty());
    assert!(database
        .journal_entries(Some(db::JournalKind::Migration))
        .unwrap()
        .iter()
        .all(|entry| entry.state == db::JournalState::Applied));
}

#[tokio::test]
async fn a_failed_master_move_releases_its_journal() {
    let path = common::temp_database_path();
    let harness = common::build_harness_at_quiet(path.clone());
    let (vault_id, ids) = three_account_setup(&harness, &path).await;
    let master_credentials =
        harness.credstore.load(&CredentialSlot::oauth_account(vault_id, ids[0])).unwrap().unwrap();
    harness
        .factory
        .arm_failure(master_credentials.as_bytes(), "read_chunk", "provider.cancelled", None)
        .unwrap();
    let removed = harness.submit_and_wait(Command::RemoveAccount { account_id: ids[0] }).await;
    let error = common::failed(&removed);
    assert_eq!(error.code.as_str(), "provider.cancelled");
    let database = db::Database::open(&path).unwrap();
    let pending = database
        .journal_entries(Some(db::JournalKind::MasterAccountMove))
        .unwrap()
        .into_iter()
        .filter(|entry| entry.state == db::JournalState::Pending)
        .count();
    assert_eq!(pending, 0, "a failed master move must not leave a pending journal");
}

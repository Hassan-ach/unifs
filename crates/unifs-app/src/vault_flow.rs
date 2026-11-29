use std::collections::BTreeMap;

use crate::error::AppError;
use crate::ids::new_uuid;
use crate::objects::VaultStore;
use crate::state::CoreState;
use crate::vault_common::{
    argon2_limits, argon2_policy, emit_recovery, emit_sync, emit_unlocked, store_for,
};
#[cfg(test)]
use crate::vault_create::ensure_empty_vault_location;
use crate::vault_create::prepare_fresh_vault;
use crate::vault_rebind::{ordered_pending_ids, store_account_id, RebindSession};
#[cfg(test)]
use crate::vault_rebind::{restore_skipped_secondary, restore_target_credentials};
use crate::vault_rebuild::{
    discover_envelope, find_bootstrap_snapshot, prepare_rebuild, PreparedRebuild,
};
use crate::vault_recovery::verify_recovery_keys_current;
#[cfg(test)]
use unifs_credstore::CredentialSlot;
use unifs_crypto::{
    derive_recovery_lookup, open_recovery_copy, seal_envelope, seal_recovery_copy, EnvelopeKeys,
    RecoveryKey,
};
use unifs_protocol::{
    CommandResult, GlobalEvent, RecoveryKeySet, SecretString, SyncStateChanged, UnlockMethod,
};
use unifs_types::{AccountRole, EncryptionMode, EnvelopeRevision, VaultId, VaultRevision};
use unifs_vault::EnvelopeObjectName;

pub(crate) async fn create(
    state: &mut CoreState,
    password: &[u8],
    encryption_default: EncryptionMode,
) -> Result<CommandResult, AppError> {
    if state.session.is_some() || state.db.vault_id()?.is_some() {
        return Err(AppError::VaultExists);
    }
    let restore_error = state.restore_deferred().err();
    if let Some(error) = &restore_error {
        tracing::warn!(
            code = error.code(),
            "deferred accounts could not be restored before vault creation"
        );
    }
    if state.pending.is_empty() && state.accounts.is_empty() {
        return Err(restore_error.unwrap_or(AppError::NoAccount));
    }
    let master = state
        .pending_order
        .iter()
        .find(|account_id| state.pending.contains_key(account_id))
        .copied()
        .or_else(|| state.pending.keys().next().copied())
        .or_else(|| state.accounts.keys().next().copied())
        .ok_or(AppError::NoAccount)?;
    let ordered_pending = ordered_pending_ids(state);
    let vault_id = VaultId::from_uuid(new_uuid(&mut state.rng)?);
    let mut rebinds = RebindSession::begin(state, vault_id, master)?;
    rebinds.commit(state)?;
    rebinds.update_pending_providers(state);
    rebinds.snapshot_finalizations();
    let roles: BTreeMap<_, _> = ordered_pending
        .iter()
        .copied()
        .enumerate()
        .map(|(index, account_id)| {
            let role = if account_id == master {
                AccountRole::Master
            } else if index == 1 {
                AccountRole::Backup
            } else {
                AccountRole::Secondary
            };
            (account_id, role)
        })
        .collect();
    rebinds.capture_key_state(state);
    state.vault_id = Some(vault_id);
    let outcome = prepare_fresh_vault(
        state,
        password,
        encryption_default,
        vault_id,
        master,
        &ordered_pending,
        &roles,
        &mut rebinds,
    )
    .await;
    let prepared_create = match outcome {
        Ok(outcome) => outcome,
        Err(error) => {
            rebinds.rollback(state, vault_id);
            return Err(error);
        }
    };
    state.session = Some(prepared_create.session);
    state.applied = prepared_create.applied;
    for (account_id, runtime) in prepared_create.deferred {
        state.accounts.entry(account_id).or_insert(runtime);
    }
    rebinds.finish(state, prepared_create.prepared);
    let _ = crate::backup::mirror(state).await;
    emit_unlocked(state, vault_id);
    emit_recovery(state, 5);
    emit_sync(state, Some(VaultRevision(0)));
    Ok(CommandResult::VaultCreated {
        vault_id,
        encryption_default,
        recovery_keys: Some(prepared_create.recovery_keys),
    })
}

pub(crate) async fn rebuild_from_cloud(
    state: &mut CoreState,
    store: &VaultStore,
    keys: EnvelopeKeys,
    envelope_revision: EnvelopeRevision,
    method: UnlockMethod,
    recovery_keys: Option<RecoveryKeySet>,
) -> Result<CommandResult, AppError> {
    if let Err(error) = state.restore_deferred() {
        tracing::warn!(
            code = error.code(),
            "deferred accounts could not be restored before the vault was rebuilt"
        );
    }
    let snapshot = find_bootstrap_snapshot(state, store, &keys).await?;
    let vault_id = snapshot.vault_id;
    let master = store_account_id(state, store)?;
    let snapshot_accounts: BTreeMap<_, _> =
        snapshot.accounts.iter().map(|record| (record.account_id, record.clone())).collect();
    let mut rebinds = RebindSession::begin(state, vault_id, master)?;
    rebinds.restrict_to_snapshot(&snapshot_accounts);
    rebinds.commit(state)?;
    rebinds.snapshot_finalizations();
    rebinds.capture_key_state(state);
    state.vault_id = Some(vault_id);
    let rebuilt = prepare_rebuild(
        state,
        store,
        &keys,
        envelope_revision,
        vault_id,
        &snapshot,
        &snapshot_accounts,
        &mut rebinds,
    )
    .await;
    let prepared_rebuild = match rebuilt {
        Ok(rebuilt) => rebuilt,
        Err(error) => {
            rebinds.rollback(state, vault_id);
            return Err(error);
        }
    };
    let PreparedRebuild { count, truncated, last_revision, prepared, session, applied, .. } =
        prepared_rebuild;
    state.session = Some(session);
    state.applied = applied;
    state.set_recovery_present(count);
    rebinds.finish(state, prepared);
    let _ = crate::backup::mirror(state).await;
    emit_unlocked(state, vault_id);
    emit_recovery(state, count);
    emit_sync(state, Some(last_revision));
    if truncated {
        let _ = state.global.try_broadcast(GlobalEvent::SyncStateChanged(SyncStateChanged {
            state: unifs_protocol::SyncState::Conflict,
            last_synced_revision: Some(last_revision),
            pending_local_changes: state.operations.running_mutations(),
        }));
    }
    Ok(CommandResult::VaultUnlocked { vault_id, envelope_revision, method, recovery_keys })
}

pub(crate) async fn unlock(
    state: &mut CoreState,
    password: &[u8],
) -> Result<CommandResult, AppError> {
    let (_, store, keys, revision) = discover_envelope(state, password).await?;
    rebuild_from_cloud(state, &store, keys, revision, UnlockMethod::Password, None).await
}

pub(crate) async fn unlock_with_recovery(
    state: &mut CoreState,
    request_id: unifs_types::RequestId,
    recovery_text: &str,
    new_password: &[u8],
) -> Result<CommandResult, AppError> {
    let recovery = RecoveryKey::parse(recovery_text).map_err(|_| AppError::RecoveryInvalidKey)?;
    let lookup = derive_recovery_lookup(&recovery)?;
    let candidates: Vec<unifs_types::AccountId> = if state.vault_id.is_some() {
        vec![state.master_account_id()?]
    } else {
        let mut ids: Vec<_> = state.pending.keys().copied().collect();
        ids.extend(state.accounts.keys().copied());
        ids.sort();
        ids.dedup();
        ids
    };
    let mut store = None;
    let mut objects = Vec::new();
    for account_id in candidates {
        let candidate = store_for(state, account_id).await?;
        let matches = candidate.find_recovery_all(&lookup.to_lower_hex()).await?;
        if !matches.is_empty() {
            store = Some(candidate);
            objects = matches;
            break;
        }
    }
    let store = store.ok_or(AppError::RecoveryCopyMissing)?;
    let previous_lookups = state.db.recovery_lookups()?;
    let mut keys = None;
    for object in &objects {
        let bytes = store.download(object).await?;
        if let Ok(opened) = open_recovery_copy(&bytes, &recovery) {
            keys = Some(opened);
            break;
        }
    }
    let keys = keys.ok_or(AppError::RecoveryInvalidKey)?;
    verify_recovery_keys_current(state, &store, &keys).await?;
    let envelopes = store.envelopes().await?;
    let current = unifs_sync::select_envelope(&envelopes).ok_or(AppError::VaultNotFound)?;
    let revision = EnvelopeRevision(current.name.revision().0.saturating_add(1));
    let envelope = seal_envelope(
        new_password,
        revision,
        &keys,
        &argon2_policy(state),
        &argon2_limits(state),
        &mut state.rng,
    )?;
    store.publish_envelope(&EnvelopeObjectName::new(revision).to_string(), &envelope).await?;
    let recovery_keys = [
        RecoveryKey::generate(&mut state.rng)?,
        RecoveryKey::generate(&mut state.rng)?,
        RecoveryKey::generate(&mut state.rng)?,
        RecoveryKey::generate(&mut state.rng)?,
        RecoveryKey::generate(&mut state.rng)?,
    ];
    let lookups = recovery_keys
        .each_ref()
        .map(derive_recovery_lookup)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    let lookup_texts: Vec<String> = lookups.iter().map(|lookup| lookup.to_lower_hex()).collect();
    state.persist_key_journal_with_previous(
        request_id,
        unifs_db::JournalKind::RecoverySetReplacement,
        "generated",
        &lookup_texts,
        &previous_lookups,
    )?;
    for (recovery_key, lookup) in recovery_keys.iter().zip(&lookups) {
        let copy = seal_recovery_copy(&keys, recovery_key, &mut state.rng)?;
        store.upload_recovery_object(&lookup.to_lower_hex(), &copy).await?;
    }
    state.persist_key_journal_with_previous(
        request_id,
        unifs_db::JournalKind::RecoverySetReplacement,
        "new_copies_uploaded",
        &lookup_texts,
        &previous_lookups,
    )?;
    let secrets = recovery_keys.each_ref().map(|key| SecretString::new(key.encode()));
    let set = RecoveryKeySet::new(secrets);
    let result =
        rebuild_from_cloud(state, &store, keys, revision, UnlockMethod::RecoveryKey, Some(set))
            .await?;
    store.delete_envelopes_except(revision).await?;
    state.set_recovery_present(5);
    emit_recovery(state, 5);
    Ok(result)
}

pub(crate) async fn change_password(
    state: &mut CoreState,
    request_id: unifs_types::RequestId,
    current: &[u8],
    new: &[u8],
) -> Result<CommandResult, AppError> {
    crate::vault_recovery::change_password(state, request_id, current, new).await
}

pub(crate) async fn regenerate_recovery(
    state: &mut CoreState,
    request_id: unifs_types::RequestId,
    password: &[u8],
) -> Result<CommandResult, AppError> {
    crate::vault_recovery::regenerate_recovery(state, request_id, password).await
}

pub(crate) async fn confirm_recovery_keys(
    state: &mut CoreState,
    request_id: unifs_types::RequestId,
) -> Result<CommandResult, AppError> {
    crate::vault_recovery::confirm_recovery_keys(state, request_id).await
}

pub(crate) async fn rotate(
    state: &mut CoreState,
    request_id: unifs_types::RequestId,
    password: &[u8],
) -> Result<CommandResult, AppError> {
    crate::vault_rotation::rotate_inner(state, request_id, password, None, &[]).await
}

pub(crate) async fn rotate_resume(
    state: &mut CoreState,
    request_id: unifs_types::RequestId,
    password: &[u8],
) -> Result<CommandResult, AppError> {
    let (_, persisted, lookups) = state
        .pending_key_journal(unifs_db::JournalKind::VaultKeyRotation)?
        .ok_or(AppError::OperationNotFound)?;
    if state.session.is_none() {
        unlock(state, password).await?;
    }
    crate::vault_rotation::rotate_inner(
        state,
        request_id,
        password,
        Some(persisted.as_str()),
        &lookups,
    )
    .await
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use unifs_provider_api::{
        AccountInfo, ByteRange, CancelFlag, Capabilities, Error as ProviderError, ListPage,
        LocationKind, MimeType, ObjectInfo, ObjectName, PageRequest, ProviderChecksumAlg,
        ProviderFuture, ProviderObjectId, ProviderTimestamp, StorageProvider, UploadSession,
        UploadToken,
    };

    use super::*;
    use crate::objects::VaultStore;

    #[derive(Clone)]
    struct StaticListing {
        vault: ProviderObjectId,
        vault_items: Vec<ObjectInfo>,
    }

    impl StaticListing {
        fn unreachable<T>() -> ProviderFuture<'static, T> {
            Box::pin(async { Err(ProviderError::internal()) })
        }
    }

    impl StorageProvider for StaticListing {
        fn capabilities(&self) -> Result<Capabilities, ProviderError> {
            Ok(Capabilities {
                piece_alignment: 1,
                checksum_algorithm: ProviderChecksumAlg::Md5,
                range_reads: false,
            })
        }

        fn account_info(&self) -> ProviderFuture<'_, AccountInfo> {
            Self::unreachable()
        }

        fn ensure_location(&self, _kind: LocationKind) -> ProviderFuture<'_, ProviderObjectId> {
            Self::unreachable()
        }

        fn begin_upload<'a>(
            &'a self,
            _location_id: &'a ProviderObjectId,
            _name: &'a ObjectName,
            _total_size: u64,
            _mime: &'a MimeType,
        ) -> ProviderFuture<'a, Box<dyn UploadSession>> {
            Self::unreachable()
        }

        fn resume_upload(
            &self,
            _token: &UploadToken,
        ) -> ProviderFuture<'_, Box<dyn UploadSession>> {
            Self::unreachable()
        }

        fn open_download(
            &self,
            _object_id: &ProviderObjectId,
            _range: Option<ByteRange>,
        ) -> ProviderFuture<'_, Box<dyn unifs_provider_api::DownloadBody>> {
            Self::unreachable()
        }

        fn stat(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo> {
            Self::unreachable()
        }

        fn find_by_name(
            &self,
            _location_id: &ProviderObjectId,
            _name: &ObjectName,
        ) -> ProviderFuture<'_, Vec<ObjectInfo>> {
            Self::unreachable()
        }

        fn list_page<'a>(
            &'a self,
            location_id: &'a ProviderObjectId,
            _request: &'a PageRequest,
            _cancel: &'a CancelFlag,
        ) -> ProviderFuture<'a, ListPage> {
            let items =
                if location_id == &self.vault { self.vault_items.clone() } else { Vec::new() };
            Box::pin(async move { Ok(ListPage { items, next_token: None }) })
        }

        fn delete_object(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ()> {
            Self::unreachable()
        }

        fn revoke(&self) -> ProviderFuture<'_, ()> {
            Self::unreachable()
        }
    }

    fn store_with(items: Vec<ObjectInfo>) -> VaultStore {
        let vault = ProviderObjectId::parse_bytes(b"vault").expect("vault id");
        let recovery = ProviderObjectId::parse_bytes(b"recovery").expect("recovery id");
        VaultStore {
            provider: Arc::new(StaticListing { vault: vault.clone(), vault_items: items }),
            vault_location: vault,
            recovery_location: recovery,
            max_object_bytes: 256 * 1024 * 1024,
        }
    }

    fn object(name: &str) -> ObjectInfo {
        let stamp = ProviderTimestamp::from_provider_string("2026-01-01T00:00:00Z".to_owned());
        ObjectInfo {
            provider_object_id: b"m1".to_vec(),
            name: name.as_bytes().to_vec(),
            size: 1,
            created_at: stamp.clone(),
            modified_at: stamp,
            checksum: None,
        }
    }

    #[tokio::test]
    async fn an_existing_cloud_vault_is_refused() {
        let error =
            ensure_empty_vault_location(&store_with(vec![object("envelope-00000000000000000001")]))
                .await
                .expect_err("an existing vault must be refused");
        assert_eq!(error.code(), "app.vault.exists");
    }

    #[tokio::test]
    async fn an_empty_cloud_location_is_accepted() {
        ensure_empty_vault_location(&store_with(Vec::new())).await.expect("empty locations");
    }

    #[test]
    fn a_late_failure_restores_the_previous_target_credential_and_keeps_the_source() {
        use unifs_credstore::{CredStore, MemoryCredStore, SecretBytes};
        use unifs_types::AccountId;

        let credstore = MemoryCredStore::new();
        let bootstrap = VaultId::from_uuid(uuid::Uuid::from_u128(1));
        let vault = VaultId::from_uuid(uuid::Uuid::from_u128(2));
        let account_id = AccountId::from_uuid(uuid::Uuid::from_u128(3));
        let source = unifs_credstore::CredentialSlot::oauth_account(bootstrap, account_id);
        let target = unifs_credstore::CredentialSlot::oauth_account(vault, account_id);
        credstore.store(&source, &SecretBytes::new(b"source".to_vec())).expect("source");
        credstore.store(&target, &SecretBytes::new(b"migrated".to_vec())).expect("target");

        restore_target_credentials(&credstore, &[(target, None)]);

        assert_eq!(credstore.load(&source).expect("load source").unwrap().as_bytes(), b"source");
        assert!(credstore.load(&target).expect("load target").is_none());
    }

    #[test]
    fn a_target_fallback_rollback_keeps_the_source_absent() {
        use std::path::PathBuf;
        use std::sync::atomic::AtomicU8;

        use unifs_credstore::{CredStore, MemoryCredStore, SecretBytes};
        use unifs_provider_api::{AuthHost, ConnectedAccount, ProviderFactory};
        use unifs_support::{build_config, Clock, ConfigValue};
        use unifs_testkit::{build_fixed_rng, build_manual_clock};
        use unifs_types::{AccountId, ProviderId};

        use crate::ops::OperationRegistry;
        use crate::ports::{AppRng, Browser, SystemFiles};
        use crate::state::CoreSettings;

        struct NoBrowser;

        impl Browser for NoBrowser {
            fn open(&self, _url: &str) -> Result<(), AppError> {
                Ok(())
            }
        }

        struct AcceptingFactory {
            provider: StaticListing,
        }

        impl ProviderFactory for AcceptingFactory {
            fn identify(&self) -> ProviderId {
                ProviderId::Gdrive
            }

            fn authorize<'a>(
                &'a self,
                _host: &'a dyn AuthHost,
            ) -> ProviderFuture<'a, ConnectedAccount> {
                StaticListing::unreachable()
            }

            fn restore(
                &self,
                _credentials: &[u8],
            ) -> Result<Box<dyn StorageProvider>, ProviderError> {
                Ok(Box::new(self.provider.clone()))
            }
        }

        let root = std::env::temp_dir().join(format!("unifs-rollback-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).expect("root");
        let db = unifs_db::Database::open(root.join("db.sqlite")).expect("db");
        let config = build_config([
            ("sync.poll_interval", ConfigValue::U64(20)),
            ("transport.max_retries", ConfigValue::U32(1)),
            ("transport.piece_size", ConfigValue::U32(1)),
            ("placement.headroom", ConfigValue::U64(0)),
            ("argon2.memory_kib", ConfigValue::U32(19_456)),
            ("argon2.iterations", ConfigValue::U32(2)),
            ("argon2.parallelism", ConfigValue::U32(1)),
        ])
        .expect("config");
        let settings =
            CoreSettings { config, cache_dir: PathBuf::from(&root), password_at_launch: false };
        let clock =
            Arc::new(build_manual_clock(1_700_000_000_000).expect("clock")) as Arc<dyn Clock>;
        let provider = StaticListing {
            vault: ProviderObjectId::parse_bytes(b"vault").expect("vault"),
            vault_items: Vec::new(),
        };
        let factory = Arc::new(AcceptingFactory { provider }) as Arc<dyn ProviderFactory>;
        let credstore = Arc::new(MemoryCredStore::new());
        let (global, _receiver) = async_broadcast::broadcast(16);
        let mut state = CoreState::new(
            settings,
            db,
            Some(factory),
            Arc::clone(&credstore) as Arc<dyn CredStore>,
            clock,
            AppRng::new(Box::new(build_fixed_rng(42))),
            Arc::new(SystemFiles),
            Arc::new(NoBrowser),
            None,
            global,
            Arc::new(OperationRegistry::new()),
            Arc::new(AtomicU8::new(0)),
        )
        .expect("state");
        let bootstrap = VaultId::from_uuid(uuid::Uuid::from_u128(1));
        let vault = VaultId::from_uuid(uuid::Uuid::from_u128(2));
        let account_id = AccountId::from_uuid(uuid::Uuid::from_u128(3));
        let source = CredentialSlot::oauth_account(bootstrap, account_id);
        let target = CredentialSlot::oauth_account(vault, account_id);
        credstore.store(&target, &SecretBytes::new(b"target".to_vec())).expect("target credential");
        state.vault_id = Some(vault);
        state.bootstrap_vault_id = bootstrap;

        let (provider, rollback) =
            restore_skipped_secondary(&state, account_id).expect("skipped restore");

        assert!(provider.is_some());
        assert!(rollback.iter().any(|(slot, previous)| *slot == source && previous.is_none()));
        std::fs::remove_dir_all(&root).ok();
    }
}

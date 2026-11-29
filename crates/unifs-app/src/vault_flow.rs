use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use unifs_credstore::{CredentialSlot, SecretBytes};
use unifs_crypto::{
    derive_recovery_lookup, open_envelope, open_recovery_copy, seal_envelope, seal_recovery_copy,
    Argon2Limits, Argon2Policy, ContainerHeader, EnvelopeKeys, KeyPurpose, PasswordChangeEvent,
    PasswordChangeJournal, RecoveryKey, RecoveryReplacementEvent, RecoveryReplacementJournal,
    SecretKey, VersionedKey,
};
use unifs_protocol::{
    CommandResult, GlobalEvent, RecoveryKeySet, RecoveryStatusChanged, SecretString,
    SyncStateChanged, UnlockMethod, VaultUnlockedEvent,
};
use unifs_provider_api::{ObjectInfo, StorageProvider};
use unifs_types::{
    AccountRecord, AccountRole, AccountStatus, EncryptionMode, EnvelopeRevision, KeyVersion,
    NodeId, NodeKind, NodeRecord, NodeStatus, PendingVaultOpKind, PendingVaultOpSummary,
    RotationScope, SnapshotPayload, StorageConfig, VaultId, VaultOp, VaultRevision,
};
use unifs_vault::{EnvelopeObjectName, SnapshotObjectName, VaultObjectName};

use crate::commit::{
    apply_record, check_vault_object_size, decode_limits, encode_options, load_store, now,
    update_sync_state,
};
use crate::error::AppError;
use crate::ids::new_uuid;
use crate::objects::VaultStore;
use crate::state::{
    credential_update_sink, switching_credential_sink, AccountRuntime, CoreState, LocationIds,
    VaultSession,
};

const MAX_ROTATION_CONVERGENCE: u32 = 8;

pub(crate) fn argon2_limits(state: &CoreState) -> Argon2Limits {
    Argon2Limits::from_config(&state.config)
}

pub(crate) fn argon2_policy(state: &CoreState) -> Argon2Policy {
    Argon2Policy::from_config(&state.config)
}

fn empty_account_record(
    account_id: unifs_types::AccountId,
    display: String,
    role: AccountRole,
    total: Option<u64>,
    used: Option<u64>,
) -> AccountRecord {
    AccountRecord {
        account_id,
        provider: unifs_types::ProviderId::Gdrive,
        display_identifier: display,
        status: AccountStatus::Active,
        role,
        total_capacity_bytes: total,
        used_capacity_bytes: used,
        provider_references: std::collections::HashMap::new(),
    }
}

struct ReboundCredential {
    source: unifs_credstore::CredentialSlot,
    target: unifs_credstore::CredentialSlot,
    previous_target: Option<SecretBytes>,
    migrate: bool,
    lock: Arc<Mutex<()>>,
    active: Arc<AtomicBool>,
    provider: Arc<dyn StorageProvider>,
    record: AccountRecord,
}

struct PreparedRebind {
    account_id: unifs_types::AccountId,
    record: AccountRecord,
    provider: Option<Arc<dyn StorageProvider>>,
    locations: LocationIds,
}

struct PreparedCreate {
    recovery_keys: RecoveryKeySet,
    prepared: Vec<PreparedRebind>,
    deferred: Vec<(unifs_types::AccountId, AccountRuntime)>,
    session: VaultSession,
    applied: unifs_sync::AppliedLog,
}

struct PreparedRebuild {
    count: u8,
    truncated: bool,
    last_revision: unifs_types::VaultRevision,
    prepared: Vec<PreparedRebind>,
    session: VaultSession,
    applied: unifs_sync::AppliedLog,
}

type CredentialRollback = Vec<(CredentialSlot, Option<SecretBytes>)>;
type SkippedRestore = (Option<Arc<dyn StorageProvider>>, CredentialRollback);
type FreshVaultUpload = (Vec<String>, Vec<ObjectInfo>, Vec<ObjectInfo>);

fn clone_credential_secret(secret: &SecretBytes) -> SecretBytes {
    SecretBytes::new(secret.as_bytes().to_vec())
}

fn clone_key_blob(blob: &unifs_crypto::SecretBytes) -> unifs_crypto::SecretBytes {
    unifs_crypto::SecretBytes::from_vec(blob.expose().to_vec())
}

struct PreviousKeyState {
    vault_id: Option<VaultId>,
    slot: CredentialSlot,
    blob: Option<unifs_crypto::SecretBytes>,
    blob_for_store: Option<SecretBytes>,
    available: bool,
}

fn capture_key_state(state: &CoreState) -> PreviousKeyState {
    PreviousKeyState {
        vault_id: state.vault_id,
        slot: state.key_slot(),
        blob: state.key_blob.as_ref().map(clone_key_blob),
        blob_for_store: state
            .key_blob
            .as_ref()
            .map(|blob| SecretBytes::new(blob.expose().to_vec())),
        available: state.credstore_available,
    }
}

fn restore_key_state(
    state: &mut CoreState,
    previous: PreviousKeyState,
    attempted_vault_id: VaultId,
) {
    state.vault_id = previous.vault_id;
    if !state.settings.password_at_launch {
        let attempted_slot = CredentialSlot::vault_keys(attempted_vault_id);
        if let Err(error) = state.credstore.delete(&attempted_slot) {
            tracing::warn!(
                slot = ?attempted_slot,
                code = error.code(),
                "a key blob from a failed vault initialization could not be removed"
            );
        }
        if let Some(blob) = previous.blob_for_store {
            if let Err(error) = state.credstore.store(&previous.slot, &blob) {
                tracing::warn!(
                    slot = ?previous.slot,
                    code = error.code(),
                    "the previous key blob could not be restored"
                );
            }
        }
    }
    state.key_blob = previous.blob;
    state.credstore_available = previous.available;
}

fn locking_guard(lock: &Arc<Mutex<()>>) -> std::sync::MutexGuard<'_, ()> {
    match lock.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn ordered_pending_ids(state: &CoreState) -> Vec<unifs_types::AccountId> {
    let mut ids: Vec<_> = state
        .pending_order
        .iter()
        .copied()
        .filter(|account_id| state.pending.contains_key(account_id))
        .collect();
    for account_id in state.pending.keys().copied() {
        if !ids.contains(&account_id) {
            ids.push(account_id);
        }
    }
    ids
}

fn store_account_id(
    state: &CoreState,
    store: &VaultStore,
) -> Result<unifs_types::AccountId, AppError> {
    for (account_id, runtime) in &state.accounts {
        if runtime.provider.as_ref().is_some_and(|provider| Arc::ptr_eq(provider, &store.provider))
        {
            return Ok(*account_id);
        }
    }
    state.master_account_id()
}

fn prepare_pending_rebind(
    state: &CoreState,
    vault_id: VaultId,
    master: unifs_types::AccountId,
) -> Result<BTreeMap<unifs_types::AccountId, ReboundCredential>, AppError> {
    let mut rebound = BTreeMap::new();
    if state.pending.is_empty() {
        return Ok(rebound);
    }
    let factory = state.factory.as_ref().ok_or(AppError::GdriveNotConfigured)?;
    for account_id in ordered_pending_ids(state) {
        let bootstrap =
            unifs_credstore::CredentialSlot::oauth_account(state.bootstrap_vault_id, account_id);
        let actual = unifs_credstore::CredentialSlot::oauth_account(vault_id, account_id);
        let Some(bytes) = state.credstore.load(&bootstrap)? else {
            if account_id == master {
                return Err(AppError::CredentialMissing);
            }
            tracing::warn!(%account_id, "a secondary bootstrap credential is missing and was skipped");
            continue;
        };
        let active = Arc::new(AtomicBool::new(false));
        let lock = Arc::new(Mutex::new(()));
        let migrate = bootstrap != actual;
        let previous_target = if migrate { state.credstore.load(&actual)? } else { None };
        let update = if migrate {
            switching_credential_sink(
                Arc::clone(&state.credstore),
                bootstrap,
                actual,
                Arc::clone(&active),
                Arc::clone(&lock),
            )
        } else {
            credential_update_sink(Arc::clone(&state.credstore), actual)
        };
        let provider = match factory.restore_with_credential_update(bytes.as_bytes(), Some(update))
        {
            Ok(provider) => provider,
            Err(error) => {
                if account_id == master {
                    return Err(AppError::Provider(error));
                }
                tracing::warn!(
                    code = error.code(),
                    %account_id,
                    "a secondary bootstrap credential could not be restored and was skipped"
                );
                continue;
            }
        };
        let display_identifier = state
            .pending
            .get(&account_id)
            .map_or_else(String::new, |pending| pending.display_identifier.clone());
        let record = state.db.account(account_id)?.unwrap_or_else(|| {
            empty_account_record(account_id, display_identifier, AccountRole::Secondary, None, None)
        });
        rebound.insert(
            account_id,
            ReboundCredential {
                source: bootstrap,
                target: actual,
                previous_target,
                migrate,
                lock,
                active,
                provider: Arc::<dyn StorageProvider>::from(provider),
                record,
            },
        );
    }
    Ok(rebound)
}

fn commit_pending_rebind(
    state: &CoreState,
    rebound: &mut BTreeMap<unifs_types::AccountId, ReboundCredential>,
) -> Result<(), AppError> {
    let mut committed = Vec::new();
    for (account_id, rebind) in rebound.iter() {
        let result = (|| -> Result<(), AppError> {
            if !rebind.migrate {
                return Ok(());
            }
            let _guard = locking_guard(&rebind.lock);
            let current =
                state.credstore.load(&rebind.source)?.ok_or(AppError::CredentialMissing)?;
            state.credstore.store(&rebind.target, &current)?;
            rebind.active.store(true, Ordering::SeqCst);
            Ok(())
        })();
        if let Err(error) = result {
            rollback_pending_rebind(state, rebound, &committed);
            return Err(error);
        }
        committed.push(*account_id);
    }
    Ok(())
}

fn restore_target_credentials(
    credstore: &dyn unifs_credstore::CredStore,
    entries: &[(unifs_credstore::CredentialSlot, Option<SecretBytes>)],
) {
    for (slot, previous) in entries {
        let restored = match previous {
            Some(secret) => credstore.store(slot, secret),
            None => credstore.delete(slot),
        };
        if let Err(error) = restored {
            tracing::warn!(
                slot = ?slot,
                code = error.code(),
                "a migrated credential could not be rolled back"
            );
        }
    }
}

fn rollback_pending_rebind(
    state: &CoreState,
    rebound: &mut BTreeMap<unifs_types::AccountId, ReboundCredential>,
    committed: &[unifs_types::AccountId],
) {
    let mut entries = Vec::new();
    for account_id in committed {
        if let Some(rebind) = rebound.get_mut(account_id) {
            let _guard = locking_guard(&rebind.lock);
            rebind.active.store(false, Ordering::SeqCst);
            if rebind.migrate {
                entries.push((
                    rebind.target,
                    rebind.previous_target.as_ref().map(clone_credential_secret),
                ));
            }
        }
    }
    restore_target_credentials(state.credstore.as_ref(), &entries);
}

fn finalization_entries(
    rebound: &BTreeMap<unifs_types::AccountId, ReboundCredential>,
) -> Vec<(unifs_credstore::CredentialSlot, Arc<Mutex<()>>)> {
    rebound
        .values()
        .filter(|rebind| rebind.migrate)
        .map(|rebind| (rebind.source, Arc::clone(&rebind.lock)))
        .collect()
}

fn finalize_pending_rebind(
    state: &CoreState,
    entries: &[(unifs_credstore::CredentialSlot, Arc<Mutex<()>>)],
) {
    for (slot, lock) in entries {
        let _guard = locking_guard(lock);
        if let Err(error) = state.credstore.delete(slot) {
            tracing::warn!(
                slot = ?slot,
                code = error.code(),
                "a bootstrap credential could not be removed after vault creation"
            );
        }
    }
}

pub(crate) fn clear_bootstrap_metadata(state: &mut CoreState) {
    if !state.pending.is_empty() || !state.deferred.is_empty() {
        return;
    }
    let Ok(Some(bootstrap)) = state.db.bootstrap_vault_id() else {
        return;
    };
    if Some(bootstrap) != state.vault_id {
        let Ok(accounts) = state.db.accounts() else {
            return;
        };
        for record in accounts {
            let slot = unifs_credstore::CredentialSlot::oauth_account(bootstrap, record.account_id);
            match state.credstore.load(&slot) {
                Ok(Some(_)) => return,
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(
                        code = error.code(),
                        "bootstrap credentials could not be checked before clearing metadata"
                    );
                    return;
                }
            }
        }
    }
    if let Err(error) = state.db.clear_bootstrap_vault_id() {
        tracing::warn!(code = error.code(), "the bootstrap vault id could not be cleared");
    }
}

fn restore_skipped_secondary(
    state: &CoreState,
    account_id: unifs_types::AccountId,
) -> Result<SkippedRestore, AppError> {
    let Some(factory) = state.factory.as_ref() else {
        return Ok((None, Vec::new()));
    };
    let vault_id = state.vault_id.ok_or(AppError::VaultLocked)?;
    let source = CredentialSlot::oauth_account(state.bootstrap_vault_id, account_id);
    let target = CredentialSlot::oauth_account(vault_id, account_id);
    let previous_source = state.credstore.load(&source)?;
    let bytes = match previous_source.as_ref() {
        Some(bytes) => Some(clone_credential_secret(bytes)),
        None => state.credstore.load(&target)?,
    };
    let Some(bytes) = bytes else {
        tracing::warn!(%account_id, "a skipped secondary account has no credential to restore");
        return Ok((None, Vec::new()));
    };
    if source == target {
        let update = credential_update_sink(Arc::clone(&state.credstore), target);
        let provider = match factory.restore_with_credential_update(bytes.as_bytes(), Some(update))
        {
            Ok(provider) => Some(Arc::<dyn StorageProvider>::from(provider)),
            Err(error) => {
                tracing::warn!(
                    code = error.code(),
                    %account_id,
                    "a skipped secondary account is unavailable until its credential is restored"
                );
                None
            }
        };
        return Ok((provider, Vec::new()));
    }
    let previous_target = state.credstore.load(&target)?;
    state.credstore.store(&target, &bytes)?;
    let update = credential_update_sink(Arc::clone(&state.credstore), target);
    match factory.restore_with_credential_update(bytes.as_bytes(), Some(update)) {
        Ok(provider) => {
            if let Err(error) = state.credstore.delete(&source) {
                tracing::warn!(
                    code = error.code(),
                    %account_id,
                    "a skipped secondary bootstrap credential could not be removed"
                );
            }
            let rollback = vec![(source, previous_source), (target, previous_target)];
            Ok((Some(Arc::<dyn StorageProvider>::from(provider)), rollback))
        }
        Err(error) => {
            restore_target_credentials(state.credstore.as_ref(), &[(target, previous_target)]);
            tracing::warn!(
                code = error.code(),
                %account_id,
                "a skipped secondary account is unavailable until its credential is restored"
            );
            Ok((None, Vec::new()))
        }
    }
}

fn prepare_finished_rebind(
    state: &CoreState,
    rebound: &BTreeMap<unifs_types::AccountId, ReboundCredential>,
    account_id: unifs_types::AccountId,
    role: AccountRole,
    record: Option<&AccountRecord>,
    skipped_rollbacks: &mut CredentialRollback,
) -> Result<PreparedRebind, AppError> {
    let pending = state.pending.get(&account_id).ok_or(AppError::AccountNotFound)?;
    let (mut record, provider) = match rebound.get(&account_id) {
        Some(rebind) => (
            record.cloned().unwrap_or_else(|| rebind.record.clone()),
            Some(Arc::clone(&rebind.provider)),
        ),
        None => {
            let (provider, rollback) = restore_skipped_secondary(state, account_id)?;
            skipped_rollbacks.extend(rollback);
            let record = record.cloned().or_else(|| state.db.account(account_id).ok().flatten());
            let record = record.unwrap_or_else(|| {
                let (total, used) = quota_fields(pending.quota);
                empty_account_record(
                    account_id,
                    pending.display_identifier.clone(),
                    role,
                    total,
                    used,
                )
            });
            (record, provider)
        }
    };
    record.role = role;
    Ok(PreparedRebind { account_id, record, provider, locations: pending.locations.clone() })
}

fn install_finished_rebinds(state: &mut CoreState, prepared: Vec<PreparedRebind>) {
    for entry in prepared {
        state.pending.remove(&entry.account_id);
        state.accounts.insert(
            entry.account_id,
            AccountRuntime {
                record: entry.record,
                provider: entry.provider,
                locations: entry.locations,
            },
        );
    }
}

fn quota_fields(quota: unifs_provider_api::QuotaState) -> (Option<u64>, Option<u64>) {
    match quota {
        unifs_provider_api::QuotaState::Finite { total_bytes, used_bytes } => {
            (Some(total_bytes), Some(used_bytes))
        }
        unifs_provider_api::QuotaState::Unlimited { used_bytes } => (None, Some(used_bytes)),
        unifs_provider_api::QuotaState::Unknown { used_bytes } => (None, used_bytes),
    }
}

fn emit_unlocked(state: &CoreState, vault_id: VaultId) {
    let _ = state.global.try_broadcast(GlobalEvent::VaultUnlocked(VaultUnlockedEvent { vault_id }));
}

fn emit_recovery(state: &CoreState, present: u8) {
    let _ = state.global.try_broadcast(GlobalEvent::RecoveryStatusChanged(RecoveryStatusChanged {
        copies_present: present,
        copies_total: 5,
    }));
}

fn emit_sync(state: &CoreState, revision: Option<VaultRevision>) {
    let _ = state.global.try_broadcast(GlobalEvent::SyncStateChanged(SyncStateChanged {
        state: unifs_protocol::SyncState::Idle,
        last_synced_revision: revision,
        pending_local_changes: state.operations.running_mutations(),
    }));
}

fn recovery_name(name: &str) -> Option<unifs_types::LookupId> {
    match VaultObjectName::parse(name) {
        Ok(VaultObjectName::RecoveryCopy(lookup)) => Some(lookup),
        _ => None,
    }
}

async fn count_recovery(state: &mut CoreState, store: &VaultStore) -> Result<u8, AppError> {
    let current = state.db.recovery_lookups()?;
    let objects = store.list_recovery().await?;
    let mut lookups = BTreeMap::new();
    for object in objects {
        if let Ok(text) = std::str::from_utf8(&object.name) {
            if let Some(lookup) = recovery_name(text) {
                if current.is_empty() || current.iter().any(|entry| entry == &lookup.to_lower_hex())
                {
                    lookups.insert(lookup, ());
                }
            }
        }
    }
    let count = u8::try_from(lookups.len()).unwrap_or(u8::MAX);
    state.set_recovery_present(count);
    Ok(count)
}

async fn prune_stale_recovery(state: &CoreState, store: &VaultStore) -> Result<(), AppError> {
    let current = state.db.recovery_lookups()?;
    if current.is_empty() {
        return Ok(());
    }
    for object in store.list_recovery().await? {
        if let Ok(text) = std::str::from_utf8(&object.name) {
            if let Some(lookup) = recovery_name(text) {
                if !current.iter().any(|entry| entry == &lookup.to_lower_hex()) {
                    store.delete(&object).await?;
                }
            }
        }
    }
    Ok(())
}

async fn ensure_empty_vault_location(store: &VaultStore) -> Result<(), AppError> {
    if !store.list_vault().await?.is_empty() || !store.list_recovery().await?.is_empty() {
        return Err(AppError::VaultExists);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn upload_fresh_vault(
    store: &VaultStore,
    envelope_name: &str,
    envelope: &[u8],
    keys: &EnvelopeKeys,
    recovery: &[RecoveryKey; 5],
    rng: &mut crate::ports::AppRng,
    snapshot_name: &SnapshotObjectName,
    snapshot_bytes: &[u8],
) -> Result<FreshVaultUpload, AppError> {
    let mut vault_objects = Vec::new();
    let mut recovery_objects = Vec::new();
    let mut lookups = Vec::new();
    let outcome: Result<(), AppError> = async {
        let object = store.upload_vault_object(envelope_name, envelope).await?;
        vault_objects.push(object);
        for key in recovery {
            let lookup = derive_recovery_lookup(key)?;
            let copy = seal_recovery_copy(keys, key, rng)?;
            let object = store.upload_recovery_object(&lookup.to_lower_hex(), &copy).await?;
            recovery_objects.push(object);
            lookups.push(lookup.to_lower_hex());
        }
        let object = store.upload_vault_object(&snapshot_name.to_string(), snapshot_bytes).await?;
        vault_objects.push(object);
        Ok(())
    }
    .await;
    if let Err(error) = outcome {
        for object in &vault_objects {
            let _ = store.delete(object).await;
        }
        for object in &recovery_objects {
            let _ = store.delete(object).await;
        }
        return Err(error);
    }
    Ok((lookups, vault_objects, recovery_objects))
}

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
    let mut rebound = prepare_pending_rebind(state, vault_id, master)?;
    commit_pending_rebind(state, &mut rebound)?;
    for (account_id, rebind) in &rebound {
        if let Some(pending) = state.pending.get_mut(account_id) {
            pending.provider = Arc::clone(&rebind.provider);
        }
    }
    let committed: Vec<_> = rebound.keys().copied().collect();
    let finalizations = finalization_entries(&rebound);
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
    let mut skipped_rollbacks: CredentialRollback = Vec::new();
    let previous_key_state = capture_key_state(state);
    state.vault_id = Some(vault_id);
    let outcome: Result<PreparedCreate, AppError> = async {
        let store = {
            let provider = state.provider(master)?;
            let vault_location =
                state.ensure_location(master, unifs_provider_api::LocationKind::Vault).await?;
            let recovery_location =
                state.ensure_location(master, unifs_provider_api::LocationKind::Recovery).await?;
            VaultStore {
                provider,
                vault_location,
                recovery_location,
                max_object_bytes: crate::commit::object_limit(state),
            }
        };
        ensure_empty_vault_location(&store).await?;
        let vault_key = SecretKey::generate(&mut state.rng)?;
        let file_key = SecretKey::generate(&mut state.rng)?;
        let keys = EnvelopeKeys::new(
            vec![VersionedKey::new(KeyVersion(1), vault_key)],
            vec![VersionedKey::new(KeyVersion(1), file_key)],
        )?;
        let created_at = now(state)?;
        let policy = argon2_policy(state);
        let limits = argon2_limits(state);
        let envelope =
            seal_envelope(password, EnvelopeRevision(1), &keys, &policy, &limits, &mut state.rng)?;
        let envelope_name = EnvelopeObjectName::new(EnvelopeRevision(1)).to_string();

        let recovery = [
            RecoveryKey::generate(&mut state.rng)?,
            RecoveryKey::generate(&mut state.rng)?,
            RecoveryKey::generate(&mut state.rng)?,
            RecoveryKey::generate(&mut state.rng)?,
            RecoveryKey::generate(&mut state.rng)?,
        ];
        let root_id = NodeId::from_uuid(uuid::Uuid::nil());
        let root = NodeRecord {
            node_id: root_id,
            parent_id: None,
            kind: NodeKind::Folder,
            name: "Unifs".to_owned(),
            created_at,
            modified_at: created_at,
            mime_type: None,
            size_bytes: None,
            stored_size_bytes: None,
            encryption_mode: EncryptionMode::Plain,
            key_version: KeyVersion(1),
            provider_hash: None,
            app_hash: None,
            status: NodeStatus::Complete,
            media_metadata: None,
            inline_thumbnail: None,
        };

        let mut records = Vec::new();
        for (index, account_id) in ordered_pending.iter().enumerate() {
            let pending = state.pending.get(account_id).ok_or(AppError::AccountNotFound)?;
            let (total, used) = quota_fields(pending.quota);
            let role = if *account_id == master {
                AccountRole::Master
            } else if index == 1 {
                AccountRole::Backup
            } else {
                AccountRole::Secondary
            };
            records.push(empty_account_record(
                *account_id,
                pending.display_identifier.clone(),
                role,
                total,
                used,
            ));
        }
        if records.is_empty() {
            for runtime in state.accounts.values() {
                records.push(runtime.record.clone());
            }
        }
        for account_id in state.deferred.keys() {
            if ordered_pending.contains(account_id) {
                continue;
            }
            if let Some(record) = state.db.account(*account_id)? {
                records.push(record);
            }
        }
        let config = StorageConfig::new_vault_default(encryption_default);
        let snapshot = SnapshotPayload {
            vault_id,
            format_version: unifs_types::VaultFormatVersion(1),
            revision: VaultRevision(0),
            vault_key_version: KeyVersion(1),
            created_at,
            accounts: records,
            nodes: vec![root],
            parts: Vec::new(),
            storage_config: config.clone(),
            pending_ops: Vec::new(),
        };
        let snapshot_name = SnapshotObjectName::new(VaultRevision(0));
        let key = keys.key_for_version(KeyPurpose::Vault, KeyVersion(1))?;
        let snapshot_bytes = unifs_vault::encode_snapshot(
            &snapshot_name,
            &snapshot,
            key,
            &encode_options(state),
            &mut state.rng,
        )?;
        check_vault_object_size(state, &snapshot_bytes)?;
        let (initial_lookups, vault_objects, recovery_objects) = upload_fresh_vault(
            &store,
            &envelope_name,
            &envelope,
            &keys,
            &recovery,
            &mut state.rng,
            &snapshot_name,
            &snapshot_bytes,
        )
        .await?;
        let finalized: Result<_, AppError> = async {
            let snapshot_accounts: BTreeMap<_, _> = snapshot
                .accounts
                .iter()
                .map(|record| (record.account_id, record.clone()))
                .collect();
            let session = VaultSession {
                state: unifs_vault::VaultState::from_snapshot(snapshot.clone())?,
                envelope_revision: EnvelopeRevision(1),
            };
            let applied = unifs_sync::AppliedLog::new(VaultRevision(0), BTreeMap::new())?;
            let mut deferred_entries = Vec::new();
            for account_id in state.deferred.keys() {
                if let Some(record) = state.db.account(*account_id)? {
                    deferred_entries.push((
                        *account_id,
                        AccountRuntime {
                            record,
                            provider: None,
                            locations: LocationIds::default(),
                        },
                    ));
                }
            }
            let mut prepared = Vec::new();
            for account_id in &ordered_pending {
                let role = roles.get(account_id).copied().ok_or(AppError::AccountNotFound)?;
                prepared.push(prepare_finished_rebind(
                    state,
                    &rebound,
                    *account_id,
                    role,
                    snapshot_accounts.get(account_id),
                    &mut skipped_rollbacks,
                )?);
            }
            state.save_keys(&keys)?;
            let mut sync = state.db.sync_state()?;
            sync.remote_revision = Some(VaultRevision(0));
            sync.last_poll = Some(created_at);
            sync.envelope_revision = Some(EnvelopeRevision(1));
            state.db.initialize_vault_with_snapshot(
                vault_id,
                state.device_id,
                &config,
                &snapshot,
                &initial_lookups,
                created_at,
                Some(&sync),
            )?;
            state.set_recovery_present(5);
            Ok(PreparedCreate {
                recovery_keys: RecoveryKeySet::new(
                    recovery.each_ref().map(|key| SecretString::new(key.encode())),
                ),
                prepared,
                deferred: deferred_entries,
                session,
                applied,
            })
        }
        .await;
        if finalized.is_err() {
            for object in &vault_objects {
                let _ = store.delete(object).await;
            }
            for object in &recovery_objects {
                let _ = store.delete(object).await;
            }
        }
        finalized
    }
    .await;
    let prepared_create = match outcome {
        Ok(outcome) => outcome,
        Err(error) => {
            rollback_pending_rebind(state, &mut rebound, &committed);
            restore_target_credentials(state.credstore.as_ref(), &skipped_rollbacks);
            restore_key_state(state, previous_key_state, vault_id);
            return Err(error);
        }
    };
    state.session = Some(prepared_create.session);
    state.applied = prepared_create.applied;
    for (account_id, runtime) in prepared_create.deferred {
        state.accounts.entry(account_id).or_insert(runtime);
    }
    install_finished_rebinds(state, prepared_create.prepared);
    finalize_pending_rebind(state, &finalizations);
    clear_bootstrap_metadata(state);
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

async fn store_for(
    state: &mut CoreState,
    account_id: unifs_types::AccountId,
) -> Result<VaultStore, AppError> {
    let provider = state.provider(account_id)?;
    let vault_location =
        state.ensure_location(account_id, unifs_provider_api::LocationKind::Vault).await?;
    let recovery_location =
        state.ensure_location(account_id, unifs_provider_api::LocationKind::Recovery).await?;
    Ok(VaultStore {
        provider,
        vault_location,
        recovery_location,
        max_object_bytes: crate::commit::object_limit(state),
    })
}

async fn verify_recovery_keys_current(
    state: &mut CoreState,
    store: &VaultStore,
    keys: &EnvelopeKeys,
) -> Result<(), AppError> {
    for (name, object) in store.snapshots().await? {
        let bytes = store.download(&object).await?;
        let header = unifs_crypto::ContainerHeader::decode(&bytes)?;
        let vault_id = match state.vault_id {
            Some(vault_id) => vault_id,
            None => VaultId::from_uuid(uuid::Uuid::from_bytes(*header.binding_id().as_bytes())),
        };
        let key_version = header.key_version();
        let Ok(key) = keys.key_for_version(KeyPurpose::Vault, key_version) else {
            return Err(AppError::RecoveryCopyStale);
        };
        match unifs_vault::decode_snapshot(&name, key, vault_id, &bytes, &decode_limits(state)) {
            Ok(_) => return Ok(()),
            Err(_) => continue,
        }
    }
    Err(AppError::RecoveryCopyStale)
}

async fn discover_envelope(
    state: &mut CoreState,
    password: &[u8],
) -> Result<(unifs_types::AccountId, VaultStore, EnvelopeKeys, EnvelopeRevision), AppError> {
    let candidates: Vec<unifs_types::AccountId> = if state.vault_id.is_some() {
        vec![state.master_account_id()?]
    } else {
        let mut ids: Vec<_> = state.pending.keys().copied().collect();
        ids.extend(state.accounts.keys().copied());
        ids.sort();
        ids.dedup();
        ids
    };
    let mut last_error = None;
    let mut saw_envelope = false;
    for account_id in candidates {
        let store = match store_for(state, account_id).await {
            Ok(store) => store,
            Err(error) => {
                last_error = Some(error);
                continue;
            }
        };
        let mut envelopes = store.envelopes().await?;
        envelopes.sort_by(|left, right| {
            right
                .name
                .revision()
                .cmp(&left.name.revision())
                .then_with(|| left.object.created_at.cmp(&right.object.created_at))
                .then_with(|| left.object.provider_object_id.cmp(&right.object.provider_object_id))
        });
        if !envelopes.is_empty() {
            saw_envelope = true;
        }
        for selected in envelopes {
            let bytes = store.download(&selected.object).await?;
            match open_envelope(password, &bytes, &argon2_limits(state)) {
                Ok(opened) => {
                    let revision = opened.revision();
                    return Ok((account_id, store, opened.into_keys(), revision));
                }
                Err(unifs_crypto::Error::Aead) => continue,
                Err(error) => return Err(AppError::Crypto(error)),
            }
        }
    }
    if saw_envelope {
        Err(AppError::InvalidPassword)
    } else if let Some(error) = last_error {
        Err(error)
    } else {
        Err(AppError::VaultNotFound)
    }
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
    let mut snapshot = None;
    for (name, object) in store.snapshots().await? {
        let bytes = store.download(&object).await?;
        let header = unifs_crypto::ContainerHeader::decode(&bytes)?;
        let vault_id = match state.vault_id {
            Some(vault_id) => vault_id,
            None => VaultId::from_uuid(uuid::Uuid::from_bytes(*header.binding_id().as_bytes())),
        };
        let key_version = header.key_version();
        let Ok(key) = keys.key_for_version(KeyPurpose::Vault, key_version) else {
            continue;
        };
        match unifs_vault::decode_snapshot(&name, key, vault_id, &bytes, &decode_limits(state)) {
            Ok(payload) => {
                snapshot = Some(payload);
                break;
            }
            Err(_) => continue,
        }
    }
    let snapshot = snapshot.ok_or(AppError::VaultCorrupt)?;
    let vault_id = snapshot.vault_id;
    let master = store_account_id(state, store)?;
    let snapshot_accounts: BTreeMap<_, _> =
        snapshot.accounts.iter().map(|record| (record.account_id, record.clone())).collect();
    let mut rebound = prepare_pending_rebind(state, vault_id, master)?;
    rebound.retain(|account_id, _| snapshot_accounts.contains_key(account_id));
    commit_pending_rebind(state, &mut rebound)?;
    let committed: Vec<_> = rebound.keys().copied().collect();
    let finalizations = finalization_entries(&rebound);
    let mut skipped_rollbacks: CredentialRollback = Vec::new();
    let previous_key_state = capture_key_state(state);
    state.vault_id = Some(vault_id);
    let rebuilt: Result<PreparedRebuild, AppError> = async {
        let candidates = store.change_records().await?;
        let max_revision = candidates
            .iter()
            .map(|candidate| candidate.name.revision().0)
            .max()
            .unwrap_or(snapshot.revision.0);
        let mut records = Vec::new();
        let mut winners = BTreeMap::new();
        let mut truncated = false;
        let mut revision = snapshot.revision.0.saturating_add(1);
        while revision <= max_revision {
            let Some(winner) =
                unifs_sync::select_revision_winner(&candidates, VaultRevision(revision))
            else {
                truncated = true;
                break;
            };
            let bytes = store.download(&winner.object).await?;
            let header = unifs_crypto::ContainerHeader::decode(&bytes)?;
            let key_version = header.key_version();
            let Ok(key) = keys.key_for_version(KeyPurpose::Vault, key_version) else {
                truncated = true;
                break;
            };
            match unifs_vault::decode_change_record(
                &winner.name,
                key,
                key_version,
                vault_id,
                &bytes,
                &decode_limits(state),
            ) {
                Ok(record) => {
                    winners.insert(revision, winner.name);
                    records.push(record);
                    revision = revision.saturating_add(1);
                }
                Err(_) => {
                    truncated = true;
                    break;
                }
            }
        }
        let replay = unifs_vault::replay(&snapshot, &records)?;
        let last_revision = replay.revision();
        let at = now(state)?;
        let count = count_recovery(state, store).await?;
        let session = VaultSession { state: replay, envelope_revision };
        let applied = unifs_sync::AppliedLog::new(last_revision, winners)?;
        let mut prepared = Vec::new();
        for account_id in rebound.keys().copied().collect::<Vec<_>>() {
            let record = snapshot_accounts.get(&account_id).ok_or(AppError::AccountNotFound)?;
            prepared.push(prepare_finished_rebind(
                state,
                &rebound,
                account_id,
                record.role,
                Some(record),
                &mut skipped_rollbacks,
            )?);
        }
        state.save_keys(&keys)?;
        let mut sync = state.db.sync_state()?;
        sync.remote_revision = Some(last_revision);
        sync.last_poll = Some(at);
        sync.envelope_revision = Some(envelope_revision);
        let outcome = state.db.rebuild_with_sync_state(
            &snapshot,
            &records,
            state.device_id,
            at,
            Some(&sync),
        )?;
        for asset in &outcome.thumbnails {
            let path = state.settings.cache_dir.join(&asset.thumb_ref);
            if let Some(parent) = path.parent() {
                state.files.ensure_dir(parent)?;
            }
            state.files.write(&path, &asset.bytes)?;
        }
        Ok(PreparedRebuild { count, truncated, last_revision, prepared, session, applied })
    }
    .await;
    let prepared_rebuild = match rebuilt {
        Ok(rebuilt) => rebuilt,
        Err(error) => {
            rollback_pending_rebind(state, &mut rebound, &committed);
            restore_target_credentials(state.credstore.as_ref(), &skipped_rollbacks);
            restore_key_state(state, previous_key_state, vault_id);
            return Err(error);
        }
    };
    let PreparedRebuild { count, truncated, last_revision, prepared, session, applied, .. } =
        prepared_rebuild;
    state.session = Some(session);
    state.applied = applied;
    state.set_recovery_present(count);
    install_finished_rebinds(state, prepared);
    finalize_pending_rebind(state, &finalizations);
    clear_bootstrap_metadata(state);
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
    state.session_state()?;
    let store = load_store(state).await?;
    let envelopes = store.envelopes().await?;
    let selected = unifs_sync::select_envelope(&envelopes).ok_or(AppError::VaultNotFound)?;
    let bytes = store.download(&selected.object).await?;
    match open_envelope(current, &bytes, &argon2_limits(state)) {
        Ok(_) => {}
        Err(unifs_crypto::Error::Aead) => return Err(AppError::InvalidPassword),
        Err(error) => return Err(AppError::Crypto(error)),
    }
    state.persist_key_journal(request_id, unifs_db::JournalKind::PasswordChange, "started", &[])?;
    let (mut journal, _effect) = PasswordChangeJournal::start();
    for _ in 0..3 {
        let envelopes = store.envelopes().await?;
        let selected = unifs_sync::select_envelope(&envelopes).ok_or(AppError::VaultNotFound)?;
        let bytes = store.download(&selected.object).await?;
        let opened = match open_envelope(current, &bytes, &argon2_limits(state)) {
            Ok(opened) => opened,
            Err(unifs_crypto::Error::Aead) => return Err(AppError::InvalidPassword),
            Err(error) => return Err(AppError::Crypto(error)),
        };
        let revision = EnvelopeRevision(opened.revision().0.saturating_add(1));
        let keys = opened.into_keys();
        let envelope = seal_envelope(
            new,
            revision,
            &keys,
            &argon2_policy(state),
            &argon2_limits(state),
            &mut state.rng,
        )?;
        match store
            .publish_envelope(&EnvelopeObjectName::new(revision).to_string(), &envelope)
            .await
        {
            Ok(_) => {
                journal.apply(PasswordChangeEvent::EnvelopeUploaded)?;
                state.persist_key_journal(
                    request_id,
                    unifs_db::JournalKind::PasswordChange,
                    "new_envelope_uploaded",
                    &[],
                )?;
                journal.apply(PasswordChangeEvent::Finish)?;
                store.delete_envelopes_except(revision).await?;
                if let Some(session) = state.session.as_mut() {
                    session.envelope_revision = revision;
                }
                state.save_keys(&keys)?;
                update_sync_state(
                    state,
                    state
                        .session
                        .as_ref()
                        .map(|session| session.state.revision())
                        .unwrap_or(VaultRevision(0)),
                    now(state)?,
                )?;
                state.finish_key_journal(
                    request_id,
                    unifs_db::JournalKind::PasswordChange,
                    "done",
                    &[],
                )?;
                return Ok(CommandResult::PasswordChanged { envelope_revision: revision });
            }
            Err(AppError::EnvelopeConflict) => {
                journal.apply(PasswordChangeEvent::EnvelopeRevisionConflict)?;
            }
            Err(error) => return Err(error),
        }
    }
    Err(AppError::EnvelopeConflict)
}

pub(crate) async fn regenerate_recovery(
    state: &mut CoreState,
    request_id: unifs_types::RequestId,
    password: &[u8],
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    if state.pending_key_journal(unifs_db::JournalKind::RecoverySetReplacement)?.is_some() {
        return Err(AppError::OperationInProgress);
    }
    let store = load_store(state).await?;
    let previous_lookups = state.db.recovery_lookups()?;
    let envelopes = store.envelopes().await?;
    let selected = unifs_sync::select_envelope(&envelopes).ok_or(AppError::VaultNotFound)?;
    let bytes = store.download(&selected.object).await?;
    let opened = match open_envelope(password, &bytes, &argon2_limits(state)) {
        Ok(opened) => opened,
        Err(unifs_crypto::Error::Aead) => return Err(AppError::InvalidPassword),
        Err(error) => return Err(AppError::Crypto(error)),
    };
    let keys = opened.into_keys();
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
    let (mut journal, _effect) = RecoveryReplacementJournal::start(lookups.clone())?;
    for (recovery, lookup) in recovery_keys.iter().zip(&lookups) {
        let copy = seal_recovery_copy(&keys, recovery, &mut state.rng)?;
        store.upload_recovery_object(&lookup.to_lower_hex(), &copy).await?;
    }
    journal.apply(RecoveryReplacementEvent::NewCopiesUploaded)?;
    state.persist_key_journal_with_previous(
        request_id,
        unifs_db::JournalKind::RecoverySetReplacement,
        "new_copies_uploaded",
        &lookup_texts,
        &previous_lookups,
    )?;
    state.save_keys(&keys)?;
    let _ = crate::backup::mirror(state).await;
    let secrets = recovery_keys.each_ref().map(|key| SecretString::new(key.encode()));
    Ok(CommandResult::RecoveryKeysRegenerated { keys: RecoveryKeySet::new(secrets) })
}

pub(crate) async fn confirm_recovery_keys(
    state: &mut CoreState,
    _request_id: unifs_types::RequestId,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let Some((journal_request, journal_state, new_lookups, previous_lookups)) =
        state.pending_key_journal_full(unifs_db::JournalKind::RecoverySetReplacement)?
    else {
        return Err(AppError::OperationNotFound);
    };
    if journal_state != "new_copies_uploaded" {
        return Err(AppError::OperationNotFound);
    }
    let store = load_store(state).await?;
    for lookup in &new_lookups {
        if store.find_recovery(lookup).await?.is_none() {
            return Err(AppError::RecoveryCopyMissing);
        }
    }
    for lookup in &previous_lookups {
        if let Some(object) = store.find_recovery(lookup).await? {
            store.delete(&object).await?;
        }
    }
    state.db.set_recovery_lookups(&new_lookups)?;
    state.persist_key_journal(
        journal_request,
        unifs_db::JournalKind::RecoverySetReplacement,
        "user_confirmed",
        &new_lookups,
    )?;
    state.persist_key_journal(
        journal_request,
        unifs_db::JournalKind::RecoverySetReplacement,
        "old_copies_deleted",
        &new_lookups,
    )?;
    state.finish_key_journal(
        journal_request,
        unifs_db::JournalKind::RecoverySetReplacement,
        "done",
        &new_lookups,
    )?;
    let count = count_recovery(state, &store).await?;
    emit_recovery(state, count);
    Ok(CommandResult::RecoveryKeysConfirmed)
}

async fn write_rotation_snapshot(
    state: &mut CoreState,
    store: &VaultStore,
    new_version: KeyVersion,
    new_key: &SecretKey,
    envelope_revision: EnvelopeRevision,
) -> Result<unifs_provider_api::ObjectInfo, AppError> {
    let revision = state.session_state()?.revision();
    let mut payload = state.session_state()?.to_snapshot_payload(now(state)?);
    payload.vault_key_version = new_version;
    let snapshot_name = SnapshotObjectName::new(revision);
    let snapshot_bytes = unifs_vault::encode_snapshot(
        &snapshot_name,
        &payload,
        new_key,
        &encode_options(state),
        &mut state.rng,
    )?;
    check_vault_object_size(state, &snapshot_bytes)?;
    let uploaded = store.upload_vault_object(&snapshot_name.to_string(), &snapshot_bytes).await?;
    let new_state = unifs_vault::VaultState::from_snapshot(payload)?;
    if let Some(session) = state.session.as_mut() {
        session.state = new_state;
        session.envelope_revision = envelope_revision;
    }
    Ok(uploaded)
}

async fn apply_newer_rotation_records(
    state: &mut CoreState,
    store: &VaultStore,
    keys: &EnvelopeKeys,
    candidates: &[unifs_sync::RevisionCandidate],
    above: VaultRevision,
) -> Result<(), AppError> {
    let mut revisions: Vec<u64> = candidates
        .iter()
        .map(|candidate| candidate.name.revision().0)
        .filter(|revision| *revision > above.0)
        .collect();
    revisions.sort_unstable();
    revisions.dedup();
    let vault_id = state.session_state()?.vault_id();
    let mut expected = above.0.saturating_add(1);
    for revision in revisions {
        if revision > expected {
            return Err(AppError::SyncPaused);
        }
        let winner = unifs_sync::select_revision_winner(candidates, VaultRevision(revision))
            .ok_or(AppError::SyncPaused)?;
        let bytes = store.download(&winner.object).await?;
        let header = ContainerHeader::decode(&bytes)?;
        let key_version = header.key_version();
        let key = keys
            .key_for_version(KeyPurpose::Vault, key_version)
            .map_err(|_| AppError::SyncStaleKey)?;
        let record = unifs_vault::decode_change_record(
            &winner.name,
            key,
            key_version,
            vault_id,
            &bytes,
            &decode_limits(state),
        )?;
        apply_record(state, &record)?;
        state.applied.record(record.revision, winner.name)?;
        update_sync_state(state, record.revision, record.created_at)?;
        expected = revision.saturating_add(1);
    }
    Ok(())
}

async fn converge_rotation_snapshot(
    state: &mut CoreState,
    store: &VaultStore,
    new_version: KeyVersion,
    new_key: &SecretKey,
    envelope_revision: EnvelopeRevision,
) -> Result<(VaultRevision, unifs_provider_api::ObjectInfo), AppError> {
    let keys = state.load_keys()?;
    let mut uploaded =
        write_rotation_snapshot(state, store, new_version, new_key, envelope_revision).await?;
    for _ in 0..MAX_ROTATION_CONVERGENCE {
        let revision = state.session_state()?.revision();
        let candidates = store.change_records().await?;
        if !candidates.iter().any(|candidate| candidate.name.revision().0 > revision.0) {
            return Ok((revision, uploaded));
        }
        apply_newer_rotation_records(state, store, &keys, &candidates, revision).await?;
        uploaded =
            write_rotation_snapshot(state, store, new_version, new_key, envelope_revision).await?;
    }
    let revision = state.session_state()?.revision();
    let candidates = store.change_records().await?;
    if candidates.iter().any(|candidate| candidate.name.revision().0 > revision.0) {
        return Err(AppError::SyncPaused);
    }
    Ok((revision, uploaded))
}

fn rotation_step(state: Option<&str>) -> u8 {
    match state {
        Some("started") => 1,
        Some("dual_key_envelope_uploaded") => 2,
        Some("new_snapshot_written") => 3,
        Some("old_key_objects_removed") => 4,
        Some("single_key_envelope_uploaded") => 5,
        Some("rotation_finished") => 6,
        Some("recovery_set_replaced") => 7,
        _ => 0,
    }
}

async fn rotate_inner(
    state: &mut CoreState,
    request_id: unifs_types::RequestId,
    password: &[u8],
    resume_state: Option<&str>,
    resume_lookups: &[String],
) -> Result<CommandResult, AppError> {
    if resume_state.is_some() && state.session.is_none() {
        unlock(state, password).await?;
    }
    state.session_state()?;
    let step = rotation_step(resume_state);
    let store = load_store(state).await?;
    let envelopes = store.envelopes().await?;
    let selected = unifs_sync::select_envelope(&envelopes).ok_or(AppError::VaultNotFound)?;
    let envelope_bytes = store.download(&selected.object).await?;
    let opened = match open_envelope(password, &envelope_bytes, &argon2_limits(state)) {
        Ok(opened) => opened,
        Err(unifs_crypto::Error::Aead) => return Err(AppError::InvalidPassword),
        Err(error) => return Err(AppError::Crypto(error)),
    };
    let current_revision = opened.revision();
    let keys = opened.into_keys();
    let device_id = state.device_id;
    let current_version = keys
        .vault_keys()
        .iter()
        .max_by_key(|entry| entry.version().0)
        .map(|entry| entry.version())
        .unwrap_or(KeyVersion(1));

    let rotation_op_id = if step == 0 {
        unifs_sync::rotation_guard(state.session_state()?, device_id, false)?;
        let summary = PendingVaultOpSummary {
            op_id: new_uuid(&mut state.rng)?,
            kind: PendingVaultOpKind::VaultKeyRotation,
            started_by_device: device_id,
            started_at: now(state)?,
            subject_account_id: None,
            note: None,
        };
        crate::commit::commit_ops(
            state,
            vec![
                VaultOp::PendingOpSet { summary: summary.clone() },
                VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id },
            ],
        )
        .await?;
        crate::commit::after_commit(state).await;
        state.persist_key_journal(
            request_id,
            unifs_db::JournalKind::VaultKeyRotation,
            "started",
            &[],
        )?;
        Some(summary.op_id)
    } else if step <= 5 {
        let existing = state
            .session_state()?
            .pending_ops()
            .values()
            .find(|pending| {
                pending.kind == PendingVaultOpKind::VaultKeyRotation
                    && pending.started_by_device == device_id
            })
            .map(|pending| pending.op_id);
        match existing {
            Some(op_id) => Some(op_id),
            None if step == 1 => {
                let summary = PendingVaultOpSummary {
                    op_id: new_uuid(&mut state.rng)?,
                    kind: PendingVaultOpKind::VaultKeyRotation,
                    started_by_device: device_id,
                    started_at: now(state)?,
                    subject_account_id: None,
                    note: None,
                };
                crate::commit::commit_ops(
                    state,
                    vec![
                        VaultOp::PendingOpSet { summary: summary.clone() },
                        VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id },
                    ],
                )
                .await?;
                crate::commit::after_commit(state).await;
                state.persist_key_journal(
                    request_id,
                    unifs_db::JournalKind::VaultKeyRotation,
                    "started",
                    &[],
                )?;
                Some(summary.op_id)
            }
            None => return Err(AppError::SyncPaused),
        }
    } else {
        None
    };

    let (new_version, new_key) = if step <= 1 {
        let version =
            KeyVersion(current_version.0.checked_add(1).ok_or(AppError::InvalidErrorCode)?);
        (version, SecretKey::generate(&mut state.rng)?)
    } else {
        (current_version, keys.key_for_version(KeyPurpose::Vault, current_version)?.duplicate())
    };

    let mut envelope_revision = current_revision;
    if step <= 1 {
        let current_key = keys.key_for_version(KeyPurpose::Vault, current_version)?.duplicate();
        let dual = EnvelopeKeys::new(
            vec![
                VersionedKey::new(current_version, current_key),
                VersionedKey::new(new_version, new_key.duplicate()),
            ],
            keys.file_keys()
                .iter()
                .map(|entry| VersionedKey::new(entry.version(), entry.key().duplicate()))
                .collect(),
        )?;
        envelope_revision = EnvelopeRevision(current_revision.0.saturating_add(1));
        let dual_envelope = seal_envelope(
            password,
            envelope_revision,
            &dual,
            &argon2_policy(state),
            &argon2_limits(state),
            &mut state.rng,
        )?;
        store
            .publish_envelope(
                &EnvelopeObjectName::new(envelope_revision).to_string(),
                &dual_envelope,
            )
            .await?;
        state.save_keys(&dual)?;
        state.persist_key_journal(
            request_id,
            unifs_db::JournalKind::VaultKeyRotation,
            "dual_key_envelope_uploaded",
            &[],
        )?;
    } else {
        state.save_keys(&keys)?;
    }

    if step <= 3 {
        let (revision, uploaded_snapshot) =
            converge_rotation_snapshot(state, &store, new_version, &new_key, envelope_revision)
                .await?;
        state.persist_key_journal(
            request_id,
            unifs_db::JournalKind::VaultKeyRotation,
            "new_snapshot_written",
            &[],
        )?;
        for (_, object) in store.snapshots().await? {
            if object.provider_object_id != uploaded_snapshot.provider_object_id {
                store.delete(&object).await?;
            }
        }
        for candidate in store.change_records().await? {
            if candidate.name.revision() <= revision {
                store.delete(&candidate.object).await?;
            }
        }
        state.persist_key_journal(
            request_id,
            unifs_db::JournalKind::VaultKeyRotation,
            "old_key_objects_removed",
            &[],
        )?;
    }

    let single = EnvelopeKeys::new(
        vec![VersionedKey::new(new_version, new_key.duplicate())],
        keys.file_keys()
            .iter()
            .map(|entry| VersionedKey::new(entry.version(), entry.key().duplicate()))
            .collect(),
    )?;
    let single_revision = if step <= 4 {
        EnvelopeRevision(envelope_revision.0.saturating_add(1))
    } else {
        current_revision
    };
    if step <= 4 {
        let single_envelope = seal_envelope(
            password,
            single_revision,
            &single,
            &argon2_policy(state),
            &argon2_limits(state),
            &mut state.rng,
        )?;
        store
            .publish_envelope(
                &EnvelopeObjectName::new(single_revision).to_string(),
                &single_envelope,
            )
            .await?;
        state.persist_key_journal(
            request_id,
            unifs_db::JournalKind::VaultKeyRotation,
            "single_key_envelope_uploaded",
            &[],
        )?;
    }

    if step <= 5 {
        crate::commit::commit_ops(
            state,
            vec![
                VaultOp::PendingOpCleared { op_id: rotation_op_id.ok_or(AppError::SyncPaused)? },
                VaultOp::RotationFinished { scope: RotationScope::VaultKey },
            ],
        )
        .await?;
        crate::commit::after_commit(state).await;
        state.persist_key_journal(
            request_id,
            unifs_db::JournalKind::VaultKeyRotation,
            "rotation_finished",
            &[],
        )?;
    }

    for candidate in store.envelopes().await? {
        if candidate.name.revision() != single_revision {
            store.delete(&candidate.object).await?;
        }
    }

    if step <= 6 {
        prune_stale_recovery(state, &store).await?;
    } else {
        for lookup in resume_lookups {
            if let Some(object) = store.find_recovery(lookup).await? {
                store.delete(&object).await?;
            }
        }
    }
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
    for (recovery, lookup) in recovery_keys.iter().zip(&lookups) {
        let copy = seal_recovery_copy(&single, recovery, &mut state.rng)?;
        store.upload_recovery_object(&lookup.to_lower_hex(), &copy).await?;
    }
    let lookup_texts: Vec<String> = lookups.iter().map(|lookup| lookup.to_lower_hex()).collect();
    state.db.set_recovery_lookups(&lookup_texts)?;
    state.persist_key_journal(
        request_id,
        unifs_db::JournalKind::VaultKeyRotation,
        "recovery_set_replaced",
        &lookup_texts,
    )?;
    state.finish_key_journal(
        request_id,
        unifs_db::JournalKind::VaultKeyRotation,
        "done",
        &lookup_texts,
    )?;
    let recovery_secrets = recovery_keys.each_ref().map(|key| SecretString::new(key.encode()));
    if let Some(session) = state.session.as_mut() {
        session.envelope_revision = single_revision;
    }
    state.save_keys(&single)?;
    let _ = crate::backup::mirror(state).await;
    state.set_recovery_present(5);
    emit_recovery(state, 5);
    let revision = state.session_state()?.revision();
    emit_sync(state, Some(revision));
    Ok(CommandResult::VaultKeyRotated {
        key_version: new_version,
        envelope_revision: single_revision,
        recovery_keys: Some(RecoveryKeySet::new(recovery_secrets)),
    })
}

pub(crate) async fn rotate(
    state: &mut CoreState,
    request_id: unifs_types::RequestId,
    password: &[u8],
) -> Result<CommandResult, AppError> {
    rotate_inner(state, request_id, password, None, &[]).await
}

pub(crate) async fn rotate_resume(
    state: &mut CoreState,
    request_id: unifs_types::RequestId,
    password: &[u8],
) -> Result<CommandResult, AppError> {
    let (_, persisted, lookups) = state
        .pending_key_journal(unifs_db::JournalKind::VaultKeyRotation)?
        .ok_or(AppError::OperationNotFound)?;
    rotate_inner(state, request_id, password, Some(persisted.as_str()), &lookups).await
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
        let db = unifs_db::Database::open(&root.join("db.sqlite")).expect("db");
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

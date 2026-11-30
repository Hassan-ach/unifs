//! Fresh vault object preparation, upload, and finalization.

use std::collections::BTreeMap;

use crypto::{
    derive_recovery_lookup, seal_envelope, seal_recovery_copy, EnvelopeKeys, KeyPurpose,
    RecoveryKey, SecretKey, VersionedKey,
};
use protocol::{CommandResult, RecoveryKeySet, SecretString};
use provider_api::ObjectInfo;
use types::{
    AccountId, AccountRole, EncryptionMode, EnvelopeRevision, KeyVersion, NodeId, NodeKind,
    NodeRecord, NodeStatus, SnapshotPayload, StorageConfig, VaultId, VaultRevision,
};
use vault::{EnvelopeObjectName, SnapshotObjectName};

use crate::commit::{check_vault_object_size, encode_options, now};
use crate::error::AppError;
use crate::ids::new_uuid;
use crate::objects::VaultStore;
use crate::ports::AppRng;
use crate::state::{AccountRuntime, CoreState, LocationIds, VaultSession};
use crate::vault_common::{argon2_limits, argon2_policy, emit_recovery, emit_sync, emit_unlocked};
use crate::vault_rebind::{
    active_provider, empty_account_record, quota_fields, PreparedRebind, RebindSession,
};

pub(crate) type FreshVaultUpload = (Vec<String>, Vec<ObjectInfo>, Vec<ObjectInfo>);

pub(crate) struct PreparedCreate {
    pub(crate) recovery_keys: RecoveryKeySet,
    pub(crate) prepared: Vec<PreparedRebind>,
    pub(crate) deferred: Vec<(AccountId, AccountRuntime)>,
    pub(crate) session: VaultSession,
    pub(crate) applied: sync::AppliedLog,
}

pub(crate) async fn ensure_empty_vault_location(store: &VaultStore) -> Result<(), AppError> {
    if !store.list_vault().await?.is_empty() || !store.list_recovery().await?.is_empty() {
        return Err(AppError::VaultExists);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn upload_fresh_vault(
    store: &VaultStore,
    envelope_name: &str,
    envelope: &[u8],
    keys: &EnvelopeKeys,
    recovery: &[RecoveryKey; 5],
    rng: &mut AppRng,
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

#[allow(clippy::too_many_arguments)]
pub(crate) async fn prepare_fresh_vault(
    state: &mut CoreState,
    password: &[u8],
    encryption_default: EncryptionMode,
    vault_id: VaultId,
    master: AccountId,
    ordered_pending: &[AccountId],
    roles: &BTreeMap<AccountId, AccountRole>,
    rebinds: &mut RebindSession,
) -> Result<PreparedCreate, AppError> {
    let store = {
        let provider = state.provider(master)?;
        let vault_location =
            state.ensure_location(master, provider_api::LocationKind::Vault).await?;
        let recovery_location =
            state.ensure_location(master, provider_api::LocationKind::Recovery).await?;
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
            active_provider(state)?,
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
        format_version: types::VaultFormatVersion(1),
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
    let snapshot_bytes = vault::encode_snapshot(
        &snapshot_name,
        &snapshot,
        key,
        &encode_options(state),
        &mut state.rng,
    )?;
    check_vault_object_size(state, &snapshot_bytes)?;
    // Persist the device-local "not acknowledged" marker before the first
    // destructive or externally visible upload, so a crash leaves a prompt.
    state.db.set_recovery_acknowledged(vault_id, false)?;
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
        let snapshot_accounts: BTreeMap<_, _> =
            snapshot.accounts.iter().map(|record| (record.account_id, record.clone())).collect();
        let session = VaultSession {
            state: vault::VaultState::from_snapshot(snapshot.clone())?,
            envelope_revision: EnvelopeRevision(1),
        };
        let applied = sync::AppliedLog::new(VaultRevision(0), BTreeMap::new())?;
        let mut deferred_entries = Vec::new();
        for account_id in state.deferred.keys() {
            if let Some(record) = state.db.account(*account_id)? {
                deferred_entries.push((
                    *account_id,
                    AccountRuntime { record, provider: None, locations: LocationIds::default() },
                ));
            }
        }
        let mut prepared = Vec::new();
        for account_id in ordered_pending {
            let role = roles.get(account_id).copied().ok_or(AppError::AccountNotFound)?;
            prepared.push(rebinds.prepare_finished(
                state,
                *account_id,
                role,
                snapshot_accounts.get(account_id),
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

pub(crate) struct CreateContext {
    pub(crate) master: AccountId,
    pub(crate) ordered_pending: Vec<AccountId>,
    pub(crate) vault_id: VaultId,
    pub(crate) roles: BTreeMap<AccountId, AccountRole>,
}

pub(crate) fn prepare_create_context(state: &mut CoreState) -> Result<CreateContext, AppError> {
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
    let ordered_pending = crate::vault_rebind::ordered_pending_ids(state);
    let vault_id = VaultId::from_uuid(new_uuid(&mut state.rng)?);
    let roles = ordered_pending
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
    Ok(CreateContext { master, ordered_pending, vault_id, roles })
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn publish_created(
    state: &mut CoreState,
    vault_id: VaultId,
    encryption_default: EncryptionMode,
    prepared: PreparedCreate,
    rebinds: &mut RebindSession,
) -> Result<CommandResult, AppError> {
    state.session = Some(prepared.session);
    state.applied = prepared.applied;
    for (account_id, runtime) in prepared.deferred {
        state.accounts.entry(account_id).or_insert(runtime);
    }
    rebinds.finish(state, prepared.prepared);
    let _ = crate::backup::mirror(state).await;
    emit_unlocked(state, vault_id);
    emit_recovery(state, 5);
    emit_sync(state, Some(VaultRevision(0)));
    Ok(CommandResult::VaultCreated {
        vault_id,
        encryption_default,
        recovery_keys: Some(prepared.recovery_keys),
    })
}

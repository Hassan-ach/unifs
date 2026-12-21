use std::collections::BTreeMap;

use crypto::{seal_envelope, EnvelopeKeys, KeyPurpose, RecoveryKey, SecretKey, VersionedKey};
use types::{
    AccountId, AccountRecord, AccountRole, EncryptionMode, EnvelopeRevision, KeyVersion, NodeId,
    NodeKind, NodeRecord, NodeStatus, SnapshotPayload, StorageConfig, Timestamp, VaultId,
    VaultRevision,
};
use vault::{EnvelopeObjectName, SnapshotObjectName};

use crate::commit::{check_vault_object_size, encode_options, now};
use crate::error::AppError;
use crate::ports::AppRng;
use crate::state::CoreState;
use crate::vault_common::{argon2_limits, argon2_policy};
use crate::vault_rebind::{active_provider, empty_account_record, quota_fields, RebindSession};

use super::finalize::finalize_create;
use super::upload::{ensure_empty_vault_location, open_fresh_vault_store, upload_fresh_vault};
use super::PreparedCreate;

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
    let store = open_fresh_vault_store(state, master).await?;
    if let Err(error) = ensure_empty_vault_location(&store).await {
        if matches!(&error, AppError::VaultExists) {
            state.remote_vault_present = Some(true);
        }
        return Err(error);
    }
    let created_at = now(state)?;
    let (keys, envelope) = generate_envelope(state, password)?;
    let envelope_name = EnvelopeObjectName::new(EnvelopeRevision(1)).to_string();
    let recovery = generate_recovery_keys(&mut state.rng)?;
    let root = root_node_record(created_at);
    let records = build_account_records(state, master, ordered_pending)?;
    let config = StorageConfig::new_vault_default(encryption_default);
    let snapshot = build_snapshot(vault_id, created_at, &records, root, config.clone())?;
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
    let prepared = finalize_create(
        state,
        &snapshot,
        &keys,
        &recovery,
        &initial_lookups,
        created_at,
        vault_id,
        ordered_pending,
        roles,
        rebinds,
    )
    .await;
    if prepared.is_err() {
        for object in &vault_objects {
            if let Err(delete_error) = store.delete(object).await {
                tracing::warn!(
                    delete_error = %delete_error,
                    "failed to delete vault object after create failure"
                );
            }
        }
        for object in &recovery_objects {
            if let Err(delete_error) = store.delete(object).await {
                tracing::warn!(
                    delete_error = %delete_error,
                    "failed to delete recovery object after create failure"
                );
            }
        }
    }
    prepared
}

fn generate_envelope(
    state: &mut CoreState,
    password: &[u8],
) -> Result<(EnvelopeKeys, Vec<u8>), AppError> {
    let vault_key = SecretKey::generate(&mut state.rng)?;
    let file_key = SecretKey::generate(&mut state.rng)?;
    let keys = EnvelopeKeys::new(
        vec![VersionedKey::new(KeyVersion(1), vault_key)],
        vec![VersionedKey::new(KeyVersion(1), file_key)],
    )?;
    let policy = argon2_policy(state);
    let limits = argon2_limits(state);
    let envelope =
        seal_envelope(password, EnvelopeRevision(1), &keys, &policy, &limits, &mut state.rng)?;
    Ok((keys, envelope))
}

fn generate_recovery_keys(rng: &mut AppRng) -> Result<[RecoveryKey; 5], AppError> {
    Ok([
        RecoveryKey::generate(rng)?,
        RecoveryKey::generate(rng)?,
        RecoveryKey::generate(rng)?,
        RecoveryKey::generate(rng)?,
        RecoveryKey::generate(rng)?,
    ])
}

fn root_node_record(created_at: Timestamp) -> NodeRecord {
    let root_id = NodeId::from_uuid(uuid::Uuid::nil());
    NodeRecord {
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
    }
}

fn build_account_records(
    state: &mut CoreState,
    master: AccountId,
    ordered_pending: &[AccountId],
) -> Result<Vec<AccountRecord>, AppError> {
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
    Ok(records)
}

fn build_snapshot(
    vault_id: VaultId,
    created_at: Timestamp,
    records: &[AccountRecord],
    root: NodeRecord,
    config: StorageConfig,
) -> Result<SnapshotPayload, AppError> {
    Ok(SnapshotPayload {
        vault_id,
        format_version: types::VaultFormatVersion(1),
        revision: VaultRevision(0),
        vault_key_version: KeyVersion(1),
        created_at,
        accounts: records.to_vec(),
        nodes: vec![root],
        parts: Vec::new(),
        storage_config: config,
        pending_ops: Vec::new(),
    })
}

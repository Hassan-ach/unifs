//! Credential-rebind helpers shared by vault creation and rebuild.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use unifs_credstore::{CredentialSlot, SecretBytes};
use unifs_provider_api::{QuotaState, StorageProvider};
use unifs_types::{AccountId, AccountRecord, AccountRole, AccountStatus, ProviderId, VaultId};

use crate::error::AppError;
use crate::objects::VaultStore;
use crate::state::{credential_update_sink, switching_credential_sink, CoreState};

pub(crate) fn empty_account_record(
    account_id: AccountId,
    display: String,
    role: AccountRole,
    total: Option<u64>,
    used: Option<u64>,
) -> AccountRecord {
    AccountRecord {
        account_id,
        provider: ProviderId::Gdrive,
        display_identifier: display,
        status: AccountStatus::Active,
        role,
        total_capacity_bytes: total,
        used_capacity_bytes: used,
        provider_references: std::collections::HashMap::new(),
    }
}

pub(crate) fn clone_credential_secret(secret: &SecretBytes) -> SecretBytes {
    SecretBytes::new(secret.as_bytes().to_vec())
}

pub(crate) fn locking_guard(lock: &Arc<Mutex<()>>) -> std::sync::MutexGuard<'_, ()> {
    match lock.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

pub(crate) fn restore_target_credentials(
    credstore: &dyn unifs_credstore::CredStore,
    entries: &[(CredentialSlot, Option<SecretBytes>)],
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

pub(crate) fn ordered_pending_ids(state: &CoreState) -> Vec<AccountId> {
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

pub(crate) fn store_account_id(
    state: &CoreState,
    store: &VaultStore,
) -> Result<AccountId, AppError> {
    for (account_id, runtime) in &state.accounts {
        if runtime.provider.as_ref().is_some_and(|provider| Arc::ptr_eq(provider, &store.provider))
        {
            return Ok(*account_id);
        }
    }
    state.master_account_id()
}

pub(crate) fn quota_fields(quota: QuotaState) -> (Option<u64>, Option<u64>) {
    match quota {
        QuotaState::Finite { total_bytes, used_bytes } => (Some(total_bytes), Some(used_bytes)),
        QuotaState::Unlimited { used_bytes } => (None, Some(used_bytes)),
        QuotaState::Unknown { used_bytes } => (None, used_bytes),
    }
}

pub(crate) struct ReboundCredential {
    source: CredentialSlot,
    target: CredentialSlot,
    previous_target: Option<SecretBytes>,
    migrate: bool,
    lock: Arc<Mutex<()>>,
    active: Arc<AtomicBool>,
    pub(crate) provider: Arc<dyn StorageProvider>,
    pub(crate) record: AccountRecord,
}

pub(crate) fn prepare_pending_rebind(
    state: &CoreState,
    vault_id: VaultId,
    master: AccountId,
) -> Result<BTreeMap<AccountId, ReboundCredential>, AppError> {
    let mut rebound = BTreeMap::new();
    if state.pending.is_empty() {
        return Ok(rebound);
    }
    let factory = state.factory.as_ref().ok_or(AppError::GdriveNotConfigured)?;
    for account_id in ordered_pending_ids(state) {
        let bootstrap = CredentialSlot::oauth_account(state.bootstrap_vault_id, account_id);
        let actual = CredentialSlot::oauth_account(vault_id, account_id);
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

pub(crate) fn commit_pending_rebind(
    state: &CoreState,
    rebound: &mut BTreeMap<AccountId, ReboundCredential>,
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

pub(crate) fn rollback_pending_rebind(
    state: &CoreState,
    rebound: &mut BTreeMap<AccountId, ReboundCredential>,
    committed: &[AccountId],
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

pub(crate) fn finalization_entries(
    rebound: &BTreeMap<AccountId, ReboundCredential>,
) -> Vec<(CredentialSlot, Arc<Mutex<()>>)> {
    rebound
        .values()
        .filter(|rebind| rebind.migrate)
        .map(|rebind| (rebind.source, Arc::clone(&rebind.lock)))
        .collect()
}

pub(crate) fn finalize_pending_rebind(
    state: &CoreState,
    entries: &[(CredentialSlot, Arc<Mutex<()>>)],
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

fn clone_key_blob(blob: &unifs_crypto::SecretBytes) -> unifs_crypto::SecretBytes {
    unifs_crypto::SecretBytes::from_vec(blob.expose().to_vec())
}

pub(crate) struct PreviousKeyState {
    vault_id: Option<VaultId>,
    slot: CredentialSlot,
    blob: Option<unifs_crypto::SecretBytes>,
    blob_for_store: Option<SecretBytes>,
    available: bool,
}

pub(crate) fn capture_key_state(state: &CoreState) -> PreviousKeyState {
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

pub(crate) fn restore_key_state(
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

//! Credential-rebind helpers shared by vault creation and rebuild.
use std::sync::{Arc, Mutex};

use credstore::{CredentialSlot, SecretBytes};
use provider_api::QuotaState;
use types::{AccountId, AccountRecord, AccountRole, AccountStatus, ProviderId};

use crate::error::AppError;
use crate::objects::VaultStore;
use crate::state::CoreState;
pub(crate) fn active_provider(state: &CoreState) -> Result<ProviderId, AppError> {
    state.factory.as_ref().map(|factory| factory.identify()).ok_or(AppError::GdriveNotConfigured)
}

pub(crate) fn empty_account_record(
    provider: ProviderId,
    account_id: AccountId,
    display: String,
    role: AccountRole,
    total: Option<u64>,
    used: Option<u64>,
) -> AccountRecord {
    AccountRecord {
        account_id,
        provider,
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
    credstore: &dyn credstore::CredStore,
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

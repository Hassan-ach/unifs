//! Credential-rebind helpers shared by vault creation and rebuild.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use credstore::{CredentialSlot, SecretBytes};
use provider_api::{QuotaState, StorageProvider};
use types::{AccountId, AccountRecord, AccountRole, AccountStatus, ProviderId, VaultId};

use crate::error::AppError;
use crate::objects::VaultStore;
use crate::state::{
    credential_update_sink, switching_credential_sink, AccountRuntime, CoreState, LocationIds,
};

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
        let record = match state.db.account(account_id)? {
            Some(record) => record,
            None => empty_account_record(
                active_provider(state)?,
                account_id,
                display_identifier,
                AccountRole::Secondary,
                None,
                None,
            ),
        };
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

fn clone_key_blob(blob: &crypto::SecretBytes) -> crypto::SecretBytes {
    crypto::SecretBytes::from_vec(blob.expose().to_vec())
}

pub(crate) struct PreviousKeyState {
    vault_id: Option<VaultId>,
    slot: CredentialSlot,
    blob: Option<crypto::SecretBytes>,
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

pub(crate) type CredentialRollback = Vec<(CredentialSlot, Option<SecretBytes>)>;
pub(crate) type SkippedRestore = (Option<Arc<dyn StorageProvider>>, CredentialRollback);

pub(crate) struct PreparedRebind {
    account_id: AccountId,
    record: AccountRecord,
    provider: Option<Arc<dyn StorageProvider>>,
    locations: LocationIds,
}

pub(crate) fn restore_skipped_secondary(
    state: &CoreState,
    account_id: AccountId,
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

pub(crate) fn prepare_finished_rebind(
    state: &CoreState,
    rebound: &BTreeMap<AccountId, ReboundCredential>,
    account_id: AccountId,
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
            let record = match record {
                Some(record) => record,
                None => {
                    let (total, used) = quota_fields(pending.quota);
                    empty_account_record(
                        active_provider(state)?,
                        account_id,
                        pending.display_identifier.clone(),
                        role,
                        total,
                        used,
                    )
                }
            };
            (record, provider)
        }
    };
    record.role = role;
    Ok(PreparedRebind { account_id, record, provider, locations: pending.locations.clone() })
}

pub(crate) fn install_finished_rebinds(state: &mut CoreState, prepared: Vec<PreparedRebind>) {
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
            let slot = credstore::CredentialSlot::oauth_account(bootstrap, record.account_id);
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

/// Owns the credential-rebind phases shared by vault creation and rebuild.
pub(crate) struct RebindSession {
    rebound: BTreeMap<AccountId, ReboundCredential>,
    committed: Vec<AccountId>,
    finalizations: Vec<(CredentialSlot, Arc<Mutex<()>>)>,
    skipped_rollbacks: CredentialRollback,
    previous_key_state: Option<PreviousKeyState>,
}

impl RebindSession {
    pub(crate) fn begin(
        state: &CoreState,
        vault_id: VaultId,
        master: AccountId,
    ) -> Result<Self, AppError> {
        Ok(Self {
            rebound: prepare_pending_rebind(state, vault_id, master)?,
            committed: Vec::new(),
            finalizations: Vec::new(),
            skipped_rollbacks: Vec::new(),
            previous_key_state: None,
        })
    }

    pub(crate) fn restrict_to_snapshot(&mut self, accounts: &BTreeMap<AccountId, AccountRecord>) {
        self.rebound.retain(|account_id, _| accounts.contains_key(account_id));
    }

    pub(crate) fn commit(&mut self, state: &CoreState) -> Result<(), AppError> {
        commit_pending_rebind(state, &mut self.rebound)?;
        self.committed = self.rebound.keys().copied().collect();
        Ok(())
    }

    pub(crate) fn account_ids(&self) -> Vec<AccountId> {
        self.rebound.keys().copied().collect()
    }

    pub(crate) fn update_pending_providers(&self, state: &mut CoreState) {
        for (account_id, rebind) in &self.rebound {
            if let Some(pending) = state.pending.get_mut(account_id) {
                pending.provider = Arc::clone(&rebind.provider);
            }
        }
    }

    pub(crate) fn snapshot_finalizations(&mut self) {
        self.finalizations = finalization_entries(&self.rebound);
    }

    pub(crate) fn capture_key_state(&mut self, state: &CoreState) {
        self.previous_key_state = Some(capture_key_state(state));
    }

    pub(crate) fn prepare_finished(
        &mut self,
        state: &CoreState,
        account_id: AccountId,
        role: AccountRole,
        record: Option<&AccountRecord>,
    ) -> Result<PreparedRebind, AppError> {
        prepare_finished_rebind(
            state,
            &self.rebound,
            account_id,
            role,
            record,
            &mut self.skipped_rollbacks,
        )
    }

    pub(crate) fn rollback(&mut self, state: &mut CoreState, attempted_vault_id: VaultId) {
        rollback_pending_rebind(state, &mut self.rebound, &self.committed);
        restore_target_credentials(state.credstore.as_ref(), &self.skipped_rollbacks);
        if let Some(previous) = self.previous_key_state.take() {
            restore_key_state(state, previous, attempted_vault_id);
        }
    }

    pub(crate) fn finish(&mut self, state: &mut CoreState, prepared: Vec<PreparedRebind>) {
        install_finished_rebinds(state, prepared);
        finalize_pending_rebind(state, &self.finalizations);
        clear_bootstrap_metadata(state);
    }
}

use super::common::*;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use credstore::{CredentialSlot, SecretBytes};
use provider_api::StorageProvider;
use types::{AccountId, AccountRecord, AccountRole, VaultId};

use crate::accounts::same_display_identifier;
use crate::error::AppError;
use crate::state::{credential_update_sink, switching_credential_sink, CoreState};
pub(crate) struct ReboundCredential {
    pub(crate) pending_id: AccountId,
    source: CredentialSlot,
    target: CredentialSlot,
    previous_target: Option<SecretBytes>,
    migrate: bool,
    lock: Arc<Mutex<()>>,
    active: Arc<AtomicBool>,
    pub(crate) provider: Arc<dyn StorageProvider>,
    pub(crate) record: AccountRecord,
}

fn reconcile_target(
    pending_id: AccountId,
    display: &str,
    snapshot_accounts: &BTreeMap<AccountId, AccountRecord>,
    claimed: &BTreeMap<AccountId, AccountId>,
) -> AccountId {
    if snapshot_accounts.contains_key(&pending_id) {
        return pending_id;
    }
    let mut matches = snapshot_accounts
        .values()
        .filter(|record| same_display_identifier(&record.display_identifier, display));
    let Some(candidate) = matches.next() else {
        return pending_id;
    };
    if matches.next().is_some() {
        tracing::warn!(
            %pending_id,
            "several vault accounts share a pending account's display identifier; the pending account was not rebound"
        );
        return pending_id;
    }
    if let Some(owner) = claimed.get(&candidate.account_id) {
        tracing::warn!(
            %pending_id,
            %owner,
            "another pending account already matched a vault account; the pending account was not rebound"
        );
        return pending_id;
    }
    candidate.account_id
}

fn reconcile_targets(
    state: &CoreState,
    snapshot_accounts: &BTreeMap<AccountId, AccountRecord>,
) -> BTreeMap<AccountId, AccountId> {
    let mut ids = ordered_pending_ids(state);
    ids.sort_by_key(|account_id| !snapshot_accounts.contains_key(account_id));
    let mut targets = BTreeMap::new();
    let mut claimed = BTreeMap::new();
    for pending_id in ids {
        let display = state
            .pending
            .get(&pending_id)
            .map_or_else(String::new, |pending| pending.display_identifier.clone());
        let target = reconcile_target(pending_id, &display, snapshot_accounts, &claimed);
        claimed.insert(target, pending_id);
        targets.insert(pending_id, target);
    }
    targets
}

pub(crate) fn prepare_pending_rebind(
    state: &CoreState,
    vault_id: VaultId,
    master: AccountId,
    snapshot_accounts: Option<&BTreeMap<AccountId, AccountRecord>>,
) -> Result<BTreeMap<AccountId, ReboundCredential>, AppError> {
    let mut rebound = BTreeMap::new();
    if state.pending.is_empty() {
        return Ok(rebound);
    }
    let factory = state.factory.as_ref().ok_or(AppError::GdriveNotConfigured)?;
    let targets = snapshot_accounts.map(|accounts| reconcile_targets(state, accounts));
    for pending_id in ordered_pending_ids(state) {
        let account_id = targets
            .as_ref()
            .and_then(|targets| targets.get(&pending_id).copied())
            .unwrap_or(pending_id);
        let bootstrap = CredentialSlot::oauth_account(state.bootstrap_vault_id, pending_id);
        let actual = CredentialSlot::oauth_account(vault_id, account_id);
        let Some(bytes) = state.credstore.load(&bootstrap)? else {
            if pending_id == master {
                return Err(AppError::CredentialMissing);
            }
            tracing::warn!(%pending_id, "a secondary bootstrap credential is missing and was skipped");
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
                if pending_id == master {
                    return Err(AppError::Provider(error));
                }
                tracing::warn!(
                    code = error.code(),
                    %pending_id,
                    "a secondary bootstrap credential could not be restored and was skipped"
                );
                continue;
            }
        };
        let display_identifier = state
            .pending
            .get(&pending_id)
            .map_or_else(String::new, |pending| pending.display_identifier.clone());
        let record = match state.db.account(pending_id)? {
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
                pending_id,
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

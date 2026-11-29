use std::sync::Arc;

use credstore::{CredentialSlot, SecretBytes};
use protocol::{AccountStatusChanged, AccountSummary, CommandResult, GlobalEvent};
use provider_api::{
    AccountInfo, AuthHost, CancelFlag, ConnectedAccount, Credentials, ProviderId, QuotaState,
    StorageProvider,
};
use support::Clock;
use types::{
    normalize_nfc, AccountId, AccountRecord, AccountRecordPatch, AccountRole, AccountStatus,
    VaultOp,
};

use crate::commit::commit_ops;
use crate::error::AppError;
use crate::ports::Browser;
use crate::state::{AccountRuntime, CoreState, LocationIds, PendingAccount};

pub(crate) struct ConnectHost {
    browser: Arc<dyn Browser>,
    cancel: CancelFlag,
    clock: Arc<dyn Clock>,
}

impl ConnectHost {
    pub(crate) fn new(
        browser: Arc<dyn Browser>,
        cancel: CancelFlag,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self { browser, cancel, clock }
    }
}

impl AuthHost for ConnectHost {
    fn open_url(&self, url: &[u8]) -> Result<(), provider_api::Error> {
        let text =
            std::str::from_utf8(url).map_err(|_| provider_api::Error::authorize_url_invalid())?;
        self.browser.open(text).map_err(|_| provider_api::Error::authorize_browser_failed())
    }

    fn cancel_flag(&self) -> &CancelFlag {
        &self.cancel
    }

    fn clock(&self) -> &dyn Clock {
        self.clock.as_ref()
    }
}

fn same_display_identifier(left: &str, right: &str) -> bool {
    let left = normalize_nfc(&normalize_nfc(left).to_lowercase());
    let right = normalize_nfc(&normalize_nfc(right).to_lowercase());
    left == right
}

fn bootstrap_credential_slot(
    state: &CoreState,
    account_id: AccountId,
) -> Result<Option<CredentialSlot>, AppError> {
    let Some(bootstrap) = state.db.bootstrap_vault_id()? else {
        return Ok(None);
    };
    Ok(Some(CredentialSlot::oauth_account(bootstrap, account_id)))
}

fn restore_credential(state: &CoreState, slot: &CredentialSlot, previous: Option<SecretBytes>) {
    let restored = match previous {
        Some(secret) => state.credstore.store(slot, &secret),
        None => state.credstore.delete(slot),
    };
    if let Err(error) = restored {
        tracing::warn!(
            slot = ?slot,
            code = error.code(),
            "a removed account credential could not be restored"
        );
    }
}

fn best_effort_delete_credential(state: &CoreState, slot: &CredentialSlot) {
    if let Err(error) = state.credstore.delete(slot) {
        tracing::warn!(
            slot = ?slot,
            code = error.code(),
            "a removed account credential could not be cleaned up"
        );
    }
}

fn quota_fields(quota: QuotaState) -> (Option<u64>, Option<u64>) {
    match quota {
        QuotaState::Finite { total_bytes, used_bytes } => (Some(total_bytes), Some(used_bytes)),
        QuotaState::Unlimited { used_bytes } => (None, Some(used_bytes)),
        QuotaState::Unknown { used_bytes } => (None, used_bytes),
    }
}

pub(crate) fn account_summary(record: &AccountRecord) -> AccountSummary {
    AccountSummary {
        account_id: record.account_id,
        provider: record.provider,
        display_identifier: record.display_identifier.clone(),
        status: record.status,
        role: record.role,
        total_capacity_bytes: record.total_capacity_bytes,
        used_capacity_bytes: record.used_capacity_bytes,
    }
}

fn emit_status(state: &CoreState, record: &AccountRecord) {
    let _ = state.global.try_broadcast(GlobalEvent::AccountStatusChanged(AccountStatusChanged {
        account_id: record.account_id,
        status: record.status,
        role: record.role,
    }));
}

fn connected(account: ConnectedAccount) -> (String, Credentials, Arc<dyn StorageProvider>) {
    let display = account.display_identifier.as_str().to_owned();
    let credentials = account.credentials;
    let provider: Arc<dyn StorageProvider> = Arc::from(account.provider);
    (display, credentials, provider)
}

async fn authorize(
    state: &mut CoreState,
    cancel: CancelFlag,
) -> Result<(String, Credentials, Arc<dyn StorageProvider>, AccountInfo), AppError> {
    let Some(factory) = state.factory.as_ref() else {
        return Err(AppError::GdriveNotConfigured);
    };
    let host = ConnectHost::new(Arc::clone(&state.browser), cancel, Arc::clone(&state.clock));
    let account = factory.authorize(&host).await?;
    let (display, credentials, provider) = connected(account);
    let info = provider.account_info().await?;
    Ok((display, credentials, provider, info))
}

fn rollback_new_credential(state: &CoreState, slot: &CredentialSlot) {
    if let Err(error) = state.credstore.delete(slot) {
        tracing::warn!(
            slot = ?slot,
            code = %error.code(),
            kind = ?error.kind(),
            "could not remove an OAuth credential left by a failed connect"
        );
    }
}

fn rollback_reconnect_credential(
    state: &CoreState,
    slot: &CredentialSlot,
    previous: Option<credstore::SecretBytes>,
) {
    let restored = match previous {
        Some(secret) => state.credstore.store(slot, &secret),
        None => state.credstore.delete(slot),
    };
    if let Err(error) = restored {
        tracing::warn!(
            slot = ?slot,
            code = %error.code(),
            kind = ?error.kind(),
            "could not restore the OAuth credential after a failed reconnect"
        );
    }
}

type RuntimeSnapshot = (Option<Arc<dyn StorageProvider>>, LocationIds, Option<AccountRecord>);

fn snapshot_runtime(state: &CoreState, account_id: AccountId) -> Option<RuntimeSnapshot> {
    state.accounts.get(&account_id).map(|runtime| {
        (runtime.provider.clone(), runtime.locations.clone(), Some(runtime.record.clone()))
    })
}

fn rollback_reconnect_runtime(
    state: &mut CoreState,
    account_id: AccountId,
    previous: Option<RuntimeSnapshot>,
) {
    if let Some(runtime) = state.accounts.get_mut(&account_id) {
        let (provider, locations, record) =
            previous.unwrap_or((None, LocationIds::default(), None));
        runtime.provider = provider;
        runtime.locations = locations;
        if let Some(record) = record {
            runtime.record = record;
        }
    }
}

pub(crate) async fn connect(
    state: &mut CoreState,
    provider: ProviderId,
    reconnect_account_id: Option<AccountId>,
    cancel: CancelFlag,
) -> Result<CommandResult, AppError> {
    let Some(factory) = state.factory.as_ref() else {
        return Err(AppError::GdriveNotConfigured);
    };
    if provider != factory.identify() {
        return Err(AppError::UnsupportedProvider);
    }
    if state.vault_id.is_some() && state.session.is_none() {
        let reconnects_active_account = reconnect_account_id.is_some_and(|account_id| {
            let runtime_active = state
                .accounts
                .get(&account_id)
                .is_some_and(|runtime| runtime.record.status == AccountStatus::Active);
            let deferred_active = state.deferred.contains_key(&account_id)
                && matches!(state.db.account(account_id), Ok(Some(record)) if record.status == AccountStatus::Active);
            runtime_active || deferred_active
        });
        if !reconnects_active_account {
            return Err(AppError::VaultLocked);
        }
    }
    match reconnect_account_id {
        Some(account_id) => reconnect(state, account_id, cancel).await,
        None => connect_new(state, cancel).await,
    }
}

async fn connect_new(state: &mut CoreState, cancel: CancelFlag) -> Result<CommandResult, AppError> {
    let (display, credentials, _, info) = authorize(state, cancel).await?;
    let duplicate = state
        .accounts
        .values()
        .any(|runtime| same_display_identifier(&runtime.record.display_identifier, &display))
        || state
            .pending
            .values()
            .any(|pending| same_display_identifier(&pending.display_identifier, &display))
        || state
            .db
            .accounts()?
            .iter()
            .any(|record| same_display_identifier(&record.display_identifier, &display));
    if duplicate {
        return Err(AppError::AccountExists);
    }
    let account_id = AccountId::from_uuid(crate::ids::new_uuid(&mut state.rng)?);
    let slot = match state.vault_id {
        Some(vault_id) => CredentialSlot::oauth_account(vault_id, account_id),
        None => CredentialSlot::oauth_account(state.bootstrap_vault_id, account_id),
    };
    let secret = credstore::SecretBytes::new(credentials.bytes().to_vec());
    state.credstore.store(&slot, &secret)?;
    let outcome = async {
        let factory = state.factory.as_ref().ok_or(AppError::GdriveNotConfigured)?;
        let provider_id = factory.identify();
        let provider = factory.restore_with_credential_update(
            credentials.bytes(),
            Some(state.credential_updater(slot)),
        )?;
        let provider: Arc<dyn StorageProvider> = Arc::from(provider);
        let (total, used) = quota_fields(info.quota);
        let record = match state.vault_id {
            Some(_vault_id) => {
                let record = AccountRecord {
                    account_id,
                    provider: provider_id,
                    display_identifier: display.clone(),
                    status: AccountStatus::Active,
                    role: AccountRole::Secondary,
                    total_capacity_bytes: total,
                    used_capacity_bytes: used,
                    provider_references: std::collections::HashMap::new(),
                };
                commit_ops(state, vec![VaultOp::AccountAdded { record: record.clone() }]).await?;
                crate::commit::after_commit(state).await;
                state.accounts.insert(
                    account_id,
                    AccountRuntime {
                        record: record.clone(),
                        provider: Some(provider),
                        locations: LocationIds::default(),
                    },
                );
                emit_status(state, &record);
                record
            }
            None => {
                let record = AccountRecord {
                    account_id,
                    provider: provider_id,
                    display_identifier: display.clone(),
                    status: AccountStatus::Active,
                    role: AccountRole::Secondary,
                    total_capacity_bytes: total,
                    used_capacity_bytes: used,
                    provider_references: std::collections::HashMap::new(),
                };
                state.db.insert_bootstrap_account(&record, state.bootstrap_vault_id)?;
                state.pending_order.push(account_id);
                state.pending.insert(
                    account_id,
                    PendingAccount {
                        display_identifier: display,
                        provider,
                        quota: info.quota,
                        locations: LocationIds::default(),
                    },
                );
                record
            }
        };
        Ok::<AccountRecord, AppError>(record)
    }
    .await;
    let record = match outcome {
        Ok(record) => record,
        Err(error) => {
            rollback_new_credential(state, &slot);
            return Err(error);
        }
    };
    Ok(CommandResult::AccountConnected { account: account_summary(&record) })
}

async fn reconnect(
    state: &mut CoreState,
    account_id: AccountId,
    cancel: CancelFlag,
) -> Result<CommandResult, AppError> {
    let existing = state.db.account(account_id)?.ok_or(AppError::AccountNotFound)?;
    let active = state.factory.as_ref().ok_or(AppError::GdriveNotConfigured)?.identify();
    if existing.provider != active {
        return Err(AppError::UnsupportedProvider);
    }
    let locked_repair = state.vault_id.is_some() && state.session.is_none();
    let (slot, bootstrap) = match state.vault_id {
        Some(vault_id) => {
            let unrestorable =
                state.accounts.get(&account_id).is_some_and(|runtime| runtime.provider.is_none())
                    || state.deferred.contains_key(&account_id);
            if existing.status != AccountStatus::Disconnected && !unrestorable && !locked_repair {
                return Err(AppError::AccountNotDisconnected);
            }
            (CredentialSlot::oauth_account(vault_id, account_id), false)
        }
        None => {
            let slot = CredentialSlot::oauth_account(state.bootstrap_vault_id, account_id);
            let needs_repair =
                !state.pending.contains_key(&account_id) || state.credstore.load(&slot)?.is_none();
            if !needs_repair {
                return Err(AppError::AccountNotDisconnected);
            }
            (slot, true)
        }
    };
    let (display, credentials, _, info) = authorize(state, cancel).await?;
    let duplicate = state.db.accounts()?.iter().any(|record| {
        record.account_id != account_id
            && same_display_identifier(&record.display_identifier, &display)
    }) || state.accounts.values().any(|runtime| {
        runtime.record.account_id != account_id
            && same_display_identifier(&runtime.record.display_identifier, &display)
    }) || state.pending.iter().any(|(pending_id, pending)| {
        *pending_id != account_id && same_display_identifier(&pending.display_identifier, &display)
    });
    if duplicate {
        return Err(AppError::AccountExists);
    }
    if locked_repair && !same_display_identifier(&display, &existing.display_identifier) {
        return Err(AppError::VaultLocked);
    }
    let previous = state.credstore.load(&slot)?;
    let stale_bootstrap = match bootstrap_credential_slot(state, account_id)? {
        Some(stale) if stale != slot => Some((stale, state.credstore.load(&stale)?)),
        _ => None,
    };
    let previous_runtime = snapshot_runtime(state, account_id);
    let previous_pending = state.pending.get(&account_id).cloned();
    let previous_deferred = state.deferred.get(&account_id).cloned();
    let secret = credstore::SecretBytes::new(credentials.bytes().to_vec());
    state.credstore.store(&slot, &secret)?;
    if let Some((stale, _)) = &stale_bootstrap {
        if let Err(error) = state.credstore.delete(stale) {
            rollback_reconnect_credential(state, &slot, previous);
            return Err(error.into());
        }
    }
    let (total, used) = quota_fields(info.quota);
    let outcome = async {
        let factory = state.factory.as_ref().ok_or(AppError::GdriveNotConfigured)?;
        let provider: Arc<dyn StorageProvider> =
            Arc::from(factory.restore_with_credential_update(
                credentials.bytes(),
                Some(state.credential_updater(slot)),
            )?);
        let mut record = existing;
        if !locked_repair {
            record.display_identifier = display.clone();
            record.status = AccountStatus::Active;
            record.total_capacity_bytes = total;
            record.used_capacity_bytes = used;
        }
        if bootstrap {
            state.db.update_bootstrap_account(&record)?;
            if !state.pending_order.contains(&account_id) {
                state.pending_order.push(account_id);
            }
            state.pending.insert(
                account_id,
                PendingAccount {
                    display_identifier: display,
                    provider,
                    quota: info.quota,
                    locations: LocationIds::default(),
                },
            );
        } else {
            if let Some(runtime) = state.accounts.get_mut(&account_id) {
                runtime.provider = Some(Arc::clone(&provider));
                runtime.locations = LocationIds::default();
                runtime.record.status = AccountStatus::Active;
            }
            if state.session.is_some() {
                let account_in_vault = state
                    .session
                    .as_ref()
                    .and_then(|session| session.state.accounts().get(&account_id))
                    .is_some();
                let operation = if account_in_vault {
                    let patch = AccountRecordPatch {
                        display_identifier: Some(display),
                        status: Some(AccountStatus::Active),
                        total_capacity_bytes: Some(total),
                        used_capacity_bytes: Some(used),
                        ..AccountRecordPatch::default()
                    };
                    VaultOp::AccountUpdated { account_id, patch }
                } else {
                    VaultOp::AccountAdded { record: record.clone() }
                };
                commit_ops(state, vec![operation]).await?;
                crate::commit::after_commit(state).await;
            }
            state.accounts.insert(
                account_id,
                AccountRuntime {
                    record: record.clone(),
                    provider: Some(provider),
                    locations: LocationIds::default(),
                },
            );
        }
        emit_status(state, &record);
        Ok::<AccountRecord, AppError>(record)
    }
    .await;
    let record = match outcome {
        Ok(record) => {
            state.deferred.remove(&account_id);
            crate::vault_rebind::clear_bootstrap_metadata(state);
            record
        }
        Err(error) => {
            rollback_reconnect_credential(state, &slot, previous);
            if let Some((stale, previous_stale)) = stale_bootstrap {
                rollback_reconnect_credential(state, &stale, previous_stale);
            }
            rollback_reconnect_runtime(state, account_id, previous_runtime);
            if bootstrap {
                state.pending.remove(&account_id);
                if let Some(pending) = previous_pending {
                    state.pending.insert(account_id, pending);
                }
            }
            if let Some(deferred) = previous_deferred {
                state.deferred.insert(account_id, deferred);
            }
            return Err(error);
        }
    };
    Ok(CommandResult::AccountConnected { account: account_summary(&record) })
}

pub(crate) async fn disconnect(
    state: &mut CoreState,
    account_id: AccountId,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let record = state.db.account(account_id)?.ok_or(AppError::AccountNotFound)?;
    let vault_id = state.vault_id.ok_or(AppError::VaultNotFound)?;
    let patch = AccountRecordPatch {
        status: Some(AccountStatus::Disconnected),
        ..AccountRecordPatch::default()
    };
    commit_ops(state, vec![VaultOp::AccountUpdated { account_id, patch }]).await?;
    crate::commit::after_commit(state).await;
    if let Some(runtime) = state.accounts.get(&account_id) {
        if let Some(provider) = &runtime.provider {
            let _ = provider.revoke().await;
        }
    }
    let slot = CredentialSlot::oauth_account(vault_id, account_id);
    state.credstore.delete(&slot)?;
    let mut updated = record;
    updated.status = AccountStatus::Disconnected;
    if let Some(runtime) = state.accounts.get_mut(&account_id) {
        runtime.record.status = AccountStatus::Disconnected;
        runtime.provider = None;
        runtime.locations = LocationIds::default();
    }
    emit_status(state, &updated);
    Ok(CommandResult::AccountDisconnected { account_id })
}

async fn remove_bootstrap(
    state: &mut CoreState,
    account_id: AccountId,
) -> Result<CommandResult, AppError> {
    state.db.account(account_id)?.ok_or(AppError::AccountNotFound)?;
    let slot = CredentialSlot::oauth_account(state.bootstrap_vault_id, account_id);
    let pending_provider =
        state.pending.get(&account_id).map(|pending| Arc::clone(&pending.provider));
    let previous = state.credstore.load(&slot)?;
    if let Err(error) = state.credstore.delete(&slot) {
        return Err(error.into());
    }
    if let Err(error) = state.db.delete_bootstrap_account(account_id) {
        restore_credential(state, &slot, previous);
        return Err(error.into());
    }
    if let Some(provider) = pending_provider {
        if let Err(error) = provider.revoke().await {
            tracing::warn!(
                code = error.code(),
                %account_id,
                "provider revocation failed after local account removal"
            );
        }
    }
    state.accounts.remove(&account_id);
    state.pending.remove(&account_id);
    state.deferred.remove(&account_id);
    state.pending_order.retain(|pending| *pending != account_id);
    Ok(CommandResult::AccountRemoved { account_id })
}

pub(crate) async fn remove(
    state: &mut CoreState,
    request_id: types::RequestId,
    account_id: AccountId,
    cancel: CancelFlag,
) -> Result<CommandResult, AppError> {
    if state.vault_id.is_none() {
        return remove_bootstrap(state, account_id).await;
    }
    state.session_state()?;
    let record = state.db.account(account_id)?.ok_or(AppError::AccountNotFound)?;
    if record.role == AccountRole::Master {
        return crate::master_move::remove_master(state, request_id, account_id, cancel).await;
    }
    let projection = state.db.projection()?;
    if projection.parts.iter().any(|part| part.account_id == account_id) {
        return crate::migration::remove_secondary(state, request_id, account_id, &cancel).await;
    }
    finish_removal(state, account_id).await
}

pub(crate) async fn finish_removal(
    state: &mut CoreState,
    account_id: AccountId,
) -> Result<CommandResult, AppError> {
    let vault_id = state.vault_id.ok_or(AppError::VaultNotFound)?;
    let vault_slot = CredentialSlot::oauth_account(vault_id, account_id);
    let bootstrap_slot = bootstrap_credential_slot(state, account_id)?;
    let previous_vault = state.credstore.load(&vault_slot)?;
    let previous_bootstrap = match bootstrap_slot {
        Some(slot) => state.credstore.load(&slot)?,
        None => None,
    };

    let mut cleanup_error = None;
    if let Err(error) = state.credstore.delete(&vault_slot) {
        cleanup_error = Some(error);
    }
    if let Some(slot) = bootstrap_slot {
        if let Err(error) = state.credstore.delete(&slot) {
            if cleanup_error.is_none() {
                cleanup_error = Some(error);
            }
        }
    }
    if let Some(error) = cleanup_error {
        restore_credential(state, &vault_slot, previous_vault);
        if let Some(slot) = bootstrap_slot {
            restore_credential(state, &slot, previous_bootstrap);
        }
        return Err(error.into());
    }

    if let Err(error) = commit_ops(state, vec![VaultOp::AccountRemoved { account_id }]).await {
        restore_credential(state, &vault_slot, previous_vault);
        if let Some(slot) = bootstrap_slot {
            restore_credential(state, &slot, previous_bootstrap);
        }
        return Err(error);
    }
    crate::commit::after_commit(state).await;
    best_effort_delete_credential(state, &vault_slot);
    if let Some(slot) = bootstrap_slot {
        best_effort_delete_credential(state, &slot);
    }
    state.accounts.remove(&account_id);
    state.pending.remove(&account_id);
    Ok(CommandResult::AccountRemoved { account_id })
}

#[cfg(test)]
mod tests {
    use super::same_display_identifier;

    #[test]
    fn display_identifiers_compare_by_nfc_and_unicode_case() {
        assert!(same_display_identifier("Cafe\u{301}@Example.com", "Café@example.com"));
        assert!(same_display_identifier("Ä@example.com", "ä@example.com"));
        assert!(!same_display_identifier("a@example.com", "b@example.com"));
    }
}

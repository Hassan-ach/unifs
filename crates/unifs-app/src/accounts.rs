use std::sync::Arc;

use unifs_credstore::CredentialSlot;
use unifs_protocol::{AccountStatusChanged, AccountSummary, CommandResult, GlobalEvent};
use unifs_provider_api::{
    AccountInfo, AuthHost, CancelFlag, ConnectedAccount, Credentials, ProviderId, QuotaState,
    StorageProvider,
};
use unifs_support::Clock;
use unifs_types::{
    AccountId, AccountRecord, AccountRecordPatch, AccountRole, AccountStatus, VaultOp,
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
    fn open_url(&self, url: &[u8]) -> Result<(), unifs_provider_api::Error> {
        let text = std::str::from_utf8(url)
            .map_err(|_| unifs_provider_api::Error::authorize_url_invalid())?;
        self.browser.open(text).map_err(|_| unifs_provider_api::Error::authorize_browser_failed())
    }

    fn cancel_flag(&self) -> &CancelFlag {
        &self.cancel
    }

    fn clock(&self) -> &dyn Clock {
        self.clock.as_ref()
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
    previous: Option<unifs_credstore::SecretBytes>,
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

type RuntimeSnapshot = (Option<Arc<dyn StorageProvider>>, LocationIds);

fn snapshot_runtime(state: &CoreState, account_id: AccountId) -> Option<RuntimeSnapshot> {
    state
        .accounts
        .get(&account_id)
        .map(|runtime| (runtime.provider.clone(), runtime.locations.clone()))
}

fn rollback_reconnect_runtime(
    state: &mut CoreState,
    account_id: AccountId,
    previous: Option<RuntimeSnapshot>,
) {
    if let Some(runtime) = state.accounts.get_mut(&account_id) {
        let (provider, locations) = previous.unwrap_or((None, LocationIds::default()));
        runtime.provider = provider;
        runtime.locations = locations;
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
    if provider != ProviderId::Gdrive || factory.identify() != ProviderId::Gdrive {
        return Err(AppError::UnsupportedProvider);
    }
    if state.vault_id.is_some() && state.session.is_none() {
        return Err(AppError::VaultLocked);
    }
    match reconnect_account_id {
        Some(account_id) => reconnect(state, account_id, cancel).await,
        None => connect_new(state, cancel).await,
    }
}

async fn connect_new(state: &mut CoreState, cancel: CancelFlag) -> Result<CommandResult, AppError> {
    let (display, credentials, _, info) = authorize(state, cancel).await?;
    let duplicate =
        state.accounts.values().any(|runtime| runtime.record.display_identifier == display)
            || state.pending.values().any(|pending| pending.display_identifier == display);
    if duplicate {
        return Err(AppError::AccountExists);
    }
    let account_id = AccountId::from_uuid(crate::ids::new_uuid(&mut state.rng)?);
    let slot = match state.vault_id {
        Some(vault_id) => CredentialSlot::oauth_account(vault_id, account_id),
        None => CredentialSlot::oauth_account(state.bootstrap_vault_id, account_id),
    };
    let secret = unifs_credstore::SecretBytes::new(credentials.bytes().to_vec());
    state.credstore.store(&slot, &secret)?;
    let outcome = async {
        let factory = state.factory.as_ref().ok_or(AppError::GdriveNotConfigured)?;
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
                    provider: ProviderId::Gdrive,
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
                state.pending_order.push(account_id);
                state.pending.insert(
                    account_id,
                    PendingAccount {
                        display_identifier: display.clone(),
                        provider,
                        quota: info.quota,
                        locations: LocationIds::default(),
                    },
                );
                AccountRecord {
                    account_id,
                    provider: ProviderId::Gdrive,
                    display_identifier: display,
                    status: AccountStatus::Active,
                    role: AccountRole::Secondary,
                    total_capacity_bytes: total,
                    used_capacity_bytes: used,
                    provider_references: std::collections::HashMap::new(),
                }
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
    if existing.status != AccountStatus::Disconnected {
        return Err(AppError::AccountNotDisconnected);
    }
    let vault_id = state.vault_id.ok_or(AppError::VaultNotFound)?;
    let (display, credentials, _, info) = authorize(state, cancel).await?;
    let slot = CredentialSlot::oauth_account(vault_id, account_id);
    let previous = state.credstore.load(&slot)?;
    let previous_runtime = snapshot_runtime(state, account_id);
    let secret = unifs_credstore::SecretBytes::new(credentials.bytes().to_vec());
    state.credstore.store(&slot, &secret)?;
    let outcome = async {
        let factory = state.factory.as_ref().ok_or(AppError::GdriveNotConfigured)?;
        let provider: Arc<dyn StorageProvider> =
            Arc::from(factory.restore_with_credential_update(
                credentials.bytes(),
                Some(state.credential_updater(slot)),
            )?);
        if let Some(runtime) = state.accounts.get_mut(&account_id) {
            runtime.provider = Some(Arc::clone(&provider));
            runtime.locations = LocationIds::default();
        }
        let (total, used) = quota_fields(info.quota);
        let patch = AccountRecordPatch {
            display_identifier: Some(display.clone()),
            status: Some(AccountStatus::Active),
            total_capacity_bytes: Some(total),
            used_capacity_bytes: Some(used),
            ..AccountRecordPatch::default()
        };
        commit_ops(state, vec![VaultOp::AccountUpdated { account_id, patch: patch.clone() }])
            .await?;
        crate::commit::after_commit(state).await;
        let mut record = existing;
        record.display_identifier = display;
        record.status = AccountStatus::Active;
        record.total_capacity_bytes = total;
        record.used_capacity_bytes = used;
        state.accounts.insert(
            account_id,
            AccountRuntime {
                record: record.clone(),
                provider: Some(provider),
                locations: LocationIds::default(),
            },
        );
        emit_status(state, &record);
        Ok::<AccountRecord, AppError>(record)
    }
    .await;
    let record = match outcome {
        Ok(record) => record,
        Err(error) => {
            rollback_reconnect_credential(state, &slot, previous);
            rollback_reconnect_runtime(state, account_id, previous_runtime);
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

pub(crate) async fn remove(
    state: &mut CoreState,
    request_id: unifs_types::RequestId,
    account_id: AccountId,
    cancel: CancelFlag,
) -> Result<CommandResult, AppError> {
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
    commit_ops(state, vec![VaultOp::AccountRemoved { account_id }]).await?;
    crate::commit::after_commit(state).await;
    let slot = CredentialSlot::oauth_account(vault_id, account_id);
    state.credstore.delete(&slot)?;
    state.accounts.remove(&account_id);
    state.pending.remove(&account_id);
    Ok(CommandResult::AccountRemoved { account_id })
}

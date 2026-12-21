use std::sync::Arc;

use credstore::CredentialSlot;
use protocol::CommandResult;
use provider_api::{
    AccountInfo, CancelFlag, Credentials, ProviderFactory, ProviderId, StorageProvider,
};
use support::Clock;
use types::{AccountId, AccountRecord, AccountRecordPatch, AccountRole, AccountStatus, VaultOp};

use crate::commit::commit_ops;
use crate::error::AppError;
use crate::ports::Browser;
use crate::state::{AccountRuntime, CoreState, LocationIds, PendingAccount};

use super::{
    account_summary, bootstrap_credential_slot, connected, emit_status, quota_fields,
    rollback_new_credential, rollback_reconnect_credential, rollback_reconnect_runtime,
    same_display_identifier, snapshot_runtime, ConnectHost,
};

pub(crate) struct AuthorizeContext {
    factory: Arc<dyn ProviderFactory>,
    browser: Arc<dyn Browser>,
    clock: Arc<dyn Clock>,
}

pub(crate) struct ConnectAuth {
    display: String,
    credentials: Credentials,
    info: AccountInfo,
}

fn reconnect_context(
    state: &CoreState,
    account_id: AccountId,
) -> Result<(CredentialSlot, bool), AppError> {
    let existing = state.db.account(account_id)?.ok_or(AppError::AccountNotFound)?;
    let active = state.factory.as_ref().ok_or(AppError::GdriveNotConfigured)?.identify();
    if existing.provider != active {
        return Err(AppError::UnsupportedProvider);
    }
    let locked_repair = state.vault_id.is_some() && state.session.is_none();
    match state.vault_id {
        Some(vault_id) => {
            let unrestorable =
                state.accounts.get(&account_id).is_some_and(|runtime| runtime.provider.is_none())
                    || state.deferred.contains_key(&account_id);
            if existing.status != AccountStatus::Disconnected && !unrestorable && !locked_repair {
                return Err(AppError::AccountNotDisconnected);
            }
            Ok((CredentialSlot::oauth_account(vault_id, account_id), false))
        }
        None => {
            let slot = CredentialSlot::oauth_account(state.bootstrap_vault_id, account_id);
            let needs_repair =
                !state.pending.contains_key(&account_id) || state.credstore.load(&slot)?.is_none();
            if !needs_repair {
                return Err(AppError::AccountNotDisconnected);
            }
            Ok((slot, true))
        }
    }
}

pub(crate) fn connect_guard(
    state: &CoreState,
    provider: ProviderId,
    reconnect_account_id: Option<AccountId>,
) -> Result<AuthorizeContext, AppError> {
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
    if let Some(account_id) = reconnect_account_id {
        let _ = reconnect_context(state, account_id)?;
    }
    Ok(AuthorizeContext {
        factory: Arc::clone(factory),
        browser: Arc::clone(&state.browser),
        clock: Arc::clone(&state.clock),
    })
}

pub(crate) async fn authorize(
    context: &AuthorizeContext,
    cancel: CancelFlag,
) -> Result<ConnectAuth, AppError> {
    let host =
        ConnectHost::new(Arc::clone(&context.browser), cancel.clone(), Arc::clone(&context.clock));
    let account = context.factory.authorize(&host).await?;
    if cancel.is_cancelled() {
        return Err(AppError::OperationCancelled);
    }
    let (display, credentials, provider) = connected(account);
    let info = provider.account_info().await?;
    if cancel.is_cancelled() {
        return Err(AppError::OperationCancelled);
    }
    Ok(ConnectAuth { display, credentials, info })
}

pub(crate) async fn connect_finish(
    state: &mut CoreState,
    provider: ProviderId,
    reconnect_account_id: Option<AccountId>,
    auth: ConnectAuth,
    cancel: CancelFlag,
) -> Result<CommandResult, AppError> {
    let Some(factory) = state.factory.as_ref() else {
        return Err(AppError::GdriveNotConfigured);
    };
    if provider != factory.identify() {
        return Err(AppError::UnsupportedProvider);
    }
    match reconnect_account_id {
        Some(account_id) => reconnect(state, account_id, auth, cancel).await,
        None => connect_new(state, auth, cancel).await,
    }
}

async fn connect_new(
    state: &mut CoreState,
    auth: ConnectAuth,
    cancel: CancelFlag,
) -> Result<CommandResult, AppError> {
    if cancel.is_cancelled() {
        return Err(AppError::OperationCancelled);
    }
    let ConnectAuth { display, credentials, info } = auth;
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
                let role = if state.pending.is_empty() && state.accounts.is_empty() {
                    AccountRole::Master
                } else {
                    AccountRole::Secondary
                };
                let record = AccountRecord {
                    account_id,
                    provider: provider_id,
                    display_identifier: display.clone(),
                    status: AccountStatus::Active,
                    role,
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
    state.reset_remote_vault_probe();
    Ok(CommandResult::AccountConnected { account: account_summary(&record) })
}

async fn reconnect(
    state: &mut CoreState,
    account_id: AccountId,
    auth: ConnectAuth,
    cancel: CancelFlag,
) -> Result<CommandResult, AppError> {
    let existing = state.db.account(account_id)?.ok_or(AppError::AccountNotFound)?;
    let locked_repair = state.vault_id.is_some() && state.session.is_none();
    let (slot, bootstrap) = reconnect_context(state, account_id)?;
    if cancel.is_cancelled() {
        return Err(AppError::OperationCancelled);
    }
    let ConnectAuth { display, credentials, info } = auth;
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
            rollback_reconnect_runtime(&mut state.accounts, account_id, previous_runtime);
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
    state.reset_remote_vault_probe();
    Ok(CommandResult::AccountConnected { account: account_summary(&record) })
}

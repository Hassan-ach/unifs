use std::sync::Arc;

use credstore::CredentialSlot;
use protocol::CommandResult;
use provider_api::CancelFlag;
use types::{AccountId, AccountRecordPatch, AccountRole, AccountStatus, VaultOp};

use crate::commit::commit_ops;
use crate::error::AppError;
use crate::state::{CoreState, LocationIds};

use super::{
    best_effort_delete_credential, bootstrap_credential_slot, emit_status, restore_credential,
};

pub(crate) async fn disconnect(
    state: &mut CoreState,
    account_id: AccountId,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let record = state.db.account(account_id)?.ok_or(AppError::AccountNotFound)?;
    if record.role == AccountRole::Master {
        return Err(AppError::MasterDisconnectForbidden);
    }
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
    state.reset_remote_vault_probe();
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
    state.reset_remote_vault_probe();
    Ok(CommandResult::AccountRemoved { account_id })
}

pub(crate) async fn remove_account(
    state: &Arc<tokio::sync::Mutex<CoreState>>,
    request_id: types::RequestId,
    account_id: AccountId,
    cancel: CancelFlag,
) -> Result<CommandResult, AppError> {
    enum Route {
        Master,
        Migration,
    }
    let route = {
        let mut guard = state.lock().await;
        if guard.vault_id.is_none() {
            return remove_bootstrap(&mut guard, account_id).await;
        }
        guard.session_state()?;
        let record = guard.db.account(account_id)?.ok_or(AppError::AccountNotFound)?;
        if record.role == AccountRole::Master {
            Route::Master
        } else if guard.db.projection()?.parts.iter().any(|part| part.account_id == account_id) {
            Route::Migration
        } else {
            return finish_removal(&mut guard, account_id).await;
        }
    };
    match route {
        Route::Master => {
            crate::master_move::remove_master(state, request_id, account_id, cancel).await
        }
        Route::Migration => {
            crate::migration::remove_secondary(state, request_id, account_id, cancel).await
        }
    }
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

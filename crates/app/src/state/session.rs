use std::sync::atomic::Ordering;
use std::sync::Arc;

use credstore::CredentialSlot;
use protocol::SessionState;
use provider_api::{LocationKind, ProviderObjectId, StorageProvider};
use types::{AccountId, VaultId};
use vault::VaultState;

use crate::error::AppError;
use crate::vault_common::store_for;
use crate::vault_rebuild::vault_account_candidates;

use super::credentials::credential_update_sink;
use super::{CoreState, LocationIds, PendingAccount};

impl CoreState {
    pub(crate) fn bus_session_state(&self) -> SessionState {
        if self.session.is_some() {
            SessionState::Unlocked
        } else if self.vault_id.is_some() || self.remote_vault_present == Some(true) {
            SessionState::Locked
        } else {
            SessionState::NoVault
        }
    }

    pub(crate) fn reset_remote_vault_probe(&mut self) {
        if self.vault_id.is_none() {
            self.remote_vault_present = None;
        }
    }

    pub(crate) async fn probe_remote_vault(&mut self) -> bool {
        if self.session.is_some() || self.vault_id.is_some() {
            return false;
        }
        if let Some(present) = self.remote_vault_present {
            return present;
        }
        let candidates = vault_account_candidates(self).unwrap_or_else(|error| {
            tracing::warn!(code = error.code(), "the cloud vault probe has no candidate account");
            Vec::new()
        });
        let mut answered = false;
        for account_id in candidates {
            match has_remote_objects(self, account_id).await {
                Ok(true) => {
                    self.remote_vault_present = Some(true);
                    return true;
                }
                Ok(false) => answered = true,
                Err(error) => tracing::warn!(
                    code = error.code(),
                    %account_id,
                    "the cloud vault probe failed for an account"
                ),
            }
        }
        if answered {
            self.remote_vault_present = Some(false);
        }
        false
    }

    pub(crate) fn restore_launch_session(&mut self) {
        if self.settings.password_at_launch {
            return;
        }
        let Some(vault_id) = self.vault_id else {
            return;
        };
        if let Err(error) = self.try_restore_launch_session(vault_id) {
            tracing::warn!(code = error.code(), "launch session restore left the vault locked");
            self.session = None;
            self.key_blob = None;
        }
    }

    pub(crate) fn set_recovery_present(&mut self, count: u8) {
        self.recovery_shared.store(count, Ordering::Relaxed);
    }

    pub(crate) fn restore_deferred(&mut self) -> Result<(), AppError> {
        if self.deferred.is_empty() {
            return Ok(());
        }
        let ids: Vec<_> = self.deferred.keys().copied().collect();
        let factory = self.factory.as_ref().ok_or(AppError::GdriveNotConfigured)?;
        let mut staged = Vec::new();
        let mut first_error = None;
        for account_id in ids {
            let Some(deferred) = self.deferred.get(&account_id).cloned() else {
                continue;
            };
            let bytes = match self.credstore.load(&deferred.slot) {
                Ok(Some(bytes)) => bytes,
                Ok(None) => {
                    tracing::warn!(
                        code = AppError::CredentialMissing.code(),
                        %account_id,
                        "a deferred account could not be restored and was kept"
                    );
                    first_error.get_or_insert(AppError::CredentialMissing);
                    continue;
                }
                Err(error) => {
                    tracing::warn!(
                        code = error.code(),
                        %account_id,
                        "a deferred account could not be restored and was kept"
                    );
                    first_error.get_or_insert(AppError::from(error));
                    continue;
                }
            };
            let update = credential_update_sink(Arc::clone(&self.credstore), deferred.slot);
            let provider =
                match factory.restore_with_credential_update(bytes.as_bytes(), Some(update)) {
                    Ok(provider) => provider,
                    Err(error) => {
                        tracing::warn!(
                            code = error.code(),
                            %account_id,
                            "a deferred account could not be restored and was kept"
                        );
                        first_error.get_or_insert(AppError::from(error));
                        continue;
                    }
                };
            staged.push((
                account_id,
                PendingAccount {
                    display_identifier: deferred.display_identifier,
                    provider: Arc::<dyn StorageProvider>::from(provider),
                    quota: deferred.quota,
                    locations: LocationIds::default(),
                },
            ));
        }
        for (account_id, pending) in staged {
            if !self.pending_order.contains(&account_id) {
                self.pending_order.push(account_id);
            }
            self.pending.insert(account_id, pending);
            self.deferred.remove(&account_id);
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    pub(crate) fn credential_updater(
        &self,
        slot: CredentialSlot,
    ) -> Arc<dyn provider_api::CredentialUpdate> {
        credential_update_sink(Arc::clone(&self.credstore), slot)
    }

    pub(crate) fn context_vault_id(&self) -> Option<VaultId> {
        self.session.as_ref().map(|session| session.state.vault_id()).or(self.vault_id)
    }

    pub(crate) fn session_state(&self) -> Result<&VaultState, AppError> {
        self.session.as_ref().map(|session| &session.state).ok_or(AppError::VaultLocked)
    }

    pub(crate) fn master_account_id(&self) -> Result<AccountId, AppError> {
        if let Some(session) = &self.session {
            if let Some(account) = session
                .state
                .accounts()
                .values()
                .find(|record| record.role == types::AccountRole::Master)
            {
                return Ok(account.account_id);
            }
        }
        if let Ok(records) = self.db.accounts() {
            if let Some(account) =
                records.into_iter().find(|record| record.role == types::AccountRole::Master)
            {
                return Ok(account.account_id);
            }
        }
        if self.vault_id.is_some() {
            return Err(AppError::MasterMissing);
        }
        self.pending
            .keys()
            .next()
            .copied()
            .or_else(|| self.accounts.keys().next().copied())
            .ok_or(AppError::MasterMissing)
    }

    pub(crate) fn provider(
        &self,
        account_id: AccountId,
    ) -> Result<Arc<dyn StorageProvider>, AppError> {
        if let Some(runtime) = self.accounts.get(&account_id) {
            if runtime.record.status != types::AccountStatus::Active {
                return Err(AppError::AccountNotFound);
            }
            if let Some(provider) = &runtime.provider {
                return Ok(Arc::clone(provider));
            }
            return Err(AppError::CredentialMissing);
        }
        if let Some(pending) = self.pending.get(&account_id) {
            return Ok(Arc::clone(&pending.provider));
        }
        if self.deferred.contains_key(&account_id) {
            return Err(AppError::CredentialMissing);
        }
        Err(AppError::AccountNotFound)
    }

    pub(crate) async fn ensure_location(
        &mut self,
        account_id: AccountId,
        kind: LocationKind,
    ) -> Result<ProviderObjectId, AppError> {
        if let Some(runtime) = self.accounts.get(&account_id) {
            if let Some(id) = runtime.locations.get(kind) {
                return Ok(id);
            }
        }
        if let Some(pending) = self.pending.get(&account_id) {
            if let Some(id) = pending.locations.get(kind) {
                return Ok(id);
            }
        }
        let provider = self.provider(account_id)?;
        let id = provider.ensure_location(kind).await?;
        if let Some(runtime) = self.accounts.get_mut(&account_id) {
            runtime.locations.set(kind, id.clone());
        } else if let Some(pending) = self.pending.get_mut(&account_id) {
            pending.locations.set(kind, id.clone());
        }
        Ok(id)
    }

    pub(crate) fn key_slot(&self) -> CredentialSlot {
        let vault_id = self.session.as_ref().map(|session| session.state.vault_id());
        CredentialSlot::vault_keys(vault_id.or(self.vault_id).unwrap_or(self.bootstrap_vault_id))
    }
}

async fn has_remote_objects(
    state: &mut CoreState,
    account_id: AccountId,
) -> Result<bool, AppError> {
    let store = store_for(state, account_id).await?;
    Ok(!store.list_vault().await?.is_empty() || !store.list_recovery().await?.is_empty())
}

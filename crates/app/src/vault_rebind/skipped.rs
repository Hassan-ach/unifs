use super::{common::*, pending::*};

use std::collections::BTreeMap;
use std::sync::Arc;

use credstore::{CredentialSlot, SecretBytes};
use provider_api::StorageProvider;
use types::{AccountId, AccountRecord, AccountRole};

use crate::error::AppError;
use crate::state::{credential_update_sink, AccountRuntime, CoreState, LocationIds};
pub(crate) type CredentialRollback = Vec<(CredentialSlot, Option<SecretBytes>)>;
pub(crate) type SkippedRestore = (Option<Arc<dyn StorageProvider>>, CredentialRollback);

pub(crate) struct PreparedRebind {
    account_id: AccountId,
    pending_id: AccountId,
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
    let rebind = rebound.get(&account_id);
    let pending_id = rebind.map_or(account_id, |rebind| rebind.pending_id);
    let pending = state.pending.get(&pending_id).ok_or(AppError::AccountNotFound)?;
    let (mut record, provider) = match rebind {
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
    Ok(PreparedRebind {
        account_id,
        pending_id,
        record,
        provider,
        locations: pending.locations.clone(),
    })
}

pub(crate) fn install_finished_rebinds(state: &mut CoreState, prepared: Vec<PreparedRebind>) {
    for entry in prepared {
        state.pending.remove(&entry.pending_id);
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

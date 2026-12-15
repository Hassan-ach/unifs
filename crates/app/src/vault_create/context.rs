use std::collections::BTreeMap;

use protocol::CommandResult;
use types::{AccountId, AccountRole, EncryptionMode, VaultId, VaultRevision};

use crate::error::AppError;
use crate::ids::new_uuid;
use crate::state::CoreState;
use crate::vault_common::{emit_recovery, emit_sync, emit_unlocked};
use crate::vault_rebind::RebindSession;

use super::PreparedCreate;

pub(crate) struct CreateContext {
    pub(crate) master: AccountId,
    pub(crate) ordered_pending: Vec<AccountId>,
    pub(crate) vault_id: VaultId,
    pub(crate) roles: BTreeMap<AccountId, AccountRole>,
}

pub(crate) fn prepare_create_context(state: &mut CoreState) -> Result<CreateContext, AppError> {
    if state.session.is_some() || state.db.vault_id()?.is_some() {
        return Err(AppError::VaultExists);
    }
    let restore_error = state.restore_deferred().err();
    if let Some(error) = &restore_error {
        tracing::warn!(
            code = error.code(),
            "deferred accounts could not be restored before vault creation"
        );
    }
    if state.pending.is_empty() && state.accounts.is_empty() {
        return Err(restore_error.unwrap_or(AppError::NoAccount));
    }
    let master = state
        .pending_order
        .iter()
        .find(|account_id| state.pending.contains_key(account_id))
        .copied()
        .or_else(|| state.pending.keys().next().copied())
        .or_else(|| state.accounts.keys().next().copied())
        .ok_or(AppError::NoAccount)?;
    let ordered_pending = crate::vault_rebind::ordered_pending_ids(state);
    let vault_id = VaultId::from_uuid(new_uuid(&mut state.rng)?);
    let roles = ordered_pending
        .iter()
        .copied()
        .enumerate()
        .map(|(index, account_id)| {
            let role = if account_id == master {
                AccountRole::Master
            } else if index == 1 {
                AccountRole::Backup
            } else {
                AccountRole::Secondary
            };
            (account_id, role)
        })
        .collect();
    Ok(CreateContext { master, ordered_pending, vault_id, roles })
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn publish_created(
    state: &mut CoreState,
    vault_id: VaultId,
    encryption_default: EncryptionMode,
    prepared: PreparedCreate,
    rebinds: &mut RebindSession,
) -> Result<CommandResult, AppError> {
    state.session = Some(prepared.session);
    state.applied = prepared.applied;
    for (account_id, runtime) in prepared.deferred {
        state.accounts.entry(account_id).or_insert(runtime);
    }
    rebinds.finish(state, prepared.prepared);
    let _ = crate::backup::mirror(state).await;
    emit_unlocked(state, vault_id);
    emit_recovery(state, 5);
    emit_sync(state, Some(VaultRevision(0)));
    Ok(CommandResult::VaultCreated {
        vault_id,
        encryption_default,
        recovery_keys: Some(prepared.recovery_keys),
    })
}

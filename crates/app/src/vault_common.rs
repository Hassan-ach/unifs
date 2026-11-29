//! Shared vault helpers used by the command-facing flows.

use crypto::{Argon2Limits, Argon2Policy};
use protocol::{GlobalEvent, RecoveryStatusChanged, SyncStateChanged, VaultUnlockedEvent};
use types::{VaultId, VaultRevision};

use crate::error::AppError;
use crate::objects::VaultStore;
use crate::state::CoreState;

pub(crate) fn argon2_limits(state: &CoreState) -> Argon2Limits {
    Argon2Limits::from_config(&state.config)
}

pub(crate) fn argon2_policy(state: &CoreState) -> Argon2Policy {
    Argon2Policy::from_config(&state.config)
}

pub(crate) fn emit_unlocked(state: &CoreState, vault_id: VaultId) {
    let _ = state.global.try_broadcast(GlobalEvent::VaultUnlocked(VaultUnlockedEvent { vault_id }));
}

pub(crate) fn emit_recovery(state: &CoreState, present: u8) {
    let _ = state.global.try_broadcast(GlobalEvent::RecoveryStatusChanged(RecoveryStatusChanged {
        copies_present: present,
        copies_total: 5,
    }));
}

pub(crate) fn emit_sync(state: &CoreState, revision: Option<VaultRevision>) {
    let _ = state.global.try_broadcast(GlobalEvent::SyncStateChanged(SyncStateChanged {
        state: protocol::SyncState::Idle,
        last_synced_revision: revision,
        pending_local_changes: state.operations.running_mutations(),
    }));
}

pub(crate) async fn store_for(
    state: &mut CoreState,
    account_id: types::AccountId,
) -> Result<VaultStore, AppError> {
    let provider = state.provider(account_id)?;
    let vault_location =
        state.ensure_location(account_id, provider_api::LocationKind::Vault).await?;
    let recovery_location =
        state.ensure_location(account_id, provider_api::LocationKind::Recovery).await?;
    Ok(VaultStore {
        provider,
        vault_location,
        recovery_location,
        max_object_bytes: crate::commit::object_limit(state),
    })
}

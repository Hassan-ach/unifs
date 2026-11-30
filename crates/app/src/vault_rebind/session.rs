//! Credential-rebind helpers shared by vault creation and rebuild.
use super::{common::*, key_state::*, pending::*, skipped::*};

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use credstore::CredentialSlot;
use types::{AccountId, AccountRecord, AccountRole, VaultId};

use crate::error::AppError;
use crate::state::CoreState;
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

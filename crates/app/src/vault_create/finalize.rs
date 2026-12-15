use std::collections::BTreeMap;

use crypto::{EnvelopeKeys, RecoveryKey};
use protocol::{RecoveryKeySet, SecretString};
use types::{
    AccountId, AccountRole, EnvelopeRevision, SnapshotPayload, Timestamp, VaultId, VaultRevision,
};

use crate::error::AppError;
use crate::state::{AccountRuntime, CoreState, LocationIds, VaultSession};
use crate::vault_rebind::RebindSession;

use super::PreparedCreate;

#[allow(clippy::too_many_arguments)]
pub(crate) async fn finalize_create(
    state: &mut CoreState,
    snapshot: &SnapshotPayload,
    keys: &EnvelopeKeys,
    recovery: &[RecoveryKey; 5],
    initial_lookups: &[String],
    created_at: Timestamp,
    vault_id: VaultId,
    ordered_pending: &[AccountId],
    roles: &BTreeMap<AccountId, AccountRole>,
    rebinds: &mut RebindSession,
) -> Result<PreparedCreate, AppError> {
    let snapshot_accounts: BTreeMap<_, _> =
        snapshot.accounts.iter().map(|record| (record.account_id, record.clone())).collect();
    let session = VaultSession {
        state: vault::VaultState::from_snapshot(snapshot.clone())?,
        envelope_revision: EnvelopeRevision(1),
    };
    let applied = sync::AppliedLog::new(VaultRevision(0), BTreeMap::new())?;
    let mut deferred_entries = Vec::new();
    for account_id in state.deferred.keys() {
        if let Some(record) = state.db.account(*account_id)? {
            deferred_entries.push((
                *account_id,
                AccountRuntime { record, provider: None, locations: LocationIds::default() },
            ));
        }
    }
    let mut prepared = Vec::new();
    for account_id in ordered_pending {
        let role = roles.get(account_id).copied().ok_or(AppError::AccountNotFound)?;
        prepared.push(rebinds.prepare_finished(
            state,
            *account_id,
            role,
            snapshot_accounts.get(account_id),
        )?);
    }
    state.save_keys(keys)?;
    let mut sync = state.db.sync_state()?;
    sync.remote_revision = Some(VaultRevision(0));
    sync.last_poll = Some(created_at);
    sync.envelope_revision = Some(EnvelopeRevision(1));
    state.db.initialize_vault_with_snapshot(
        vault_id,
        state.device_id,
        &snapshot.storage_config,
        snapshot,
        initial_lookups,
        created_at,
        Some(&sync),
    )?;
    state.set_recovery_present(5);
    Ok(PreparedCreate {
        recovery_keys: RecoveryKeySet::new(
            recovery.each_ref().map(|key| SecretString::new(key.encode())),
        ),
        prepared,
        deferred: deferred_entries,
        session,
        applied,
    })
}

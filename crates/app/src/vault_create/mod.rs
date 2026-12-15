mod context;
mod finalize;
mod prepare;
mod upload;

pub(crate) use context::{prepare_create_context, publish_created};
pub(crate) use prepare::prepare_fresh_vault;
#[cfg(test)]
pub(crate) use upload::ensure_empty_vault_location;

use protocol::RecoveryKeySet;
use provider_api::ObjectInfo;
use types::AccountId;

use crate::state::{AccountRuntime, VaultSession};
use crate::vault_rebind::PreparedRebind;

pub(crate) type FreshVaultUpload = (Vec<String>, Vec<ObjectInfo>, Vec<ObjectInfo>);

pub(crate) struct PreparedCreate {
    pub(crate) recovery_keys: RecoveryKeySet,
    pub(crate) prepared: Vec<PreparedRebind>,
    pub(crate) deferred: Vec<(AccountId, AccountRuntime)>,
    pub(crate) session: VaultSession,
    pub(crate) applied: sync::AppliedLog,
}

use serde::{Deserialize, Serialize};
use unifs_types::{
    AccountId, AccountRole, AccountStatus, NodeId, RequestId, VaultId, VaultRevision,
};

use crate::dto::{FlagReason, OperationKind, Progress, SyncState};
use crate::error::ErrorDto;
use crate::result::CommandResult;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "event", content = "payload")]
pub enum RequestEvent {
    Accepted,
    Progress(Progress),
    Completed(CommandResult),
    Failed(ErrorDto),
}

impl RequestEvent {
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Completed(_) | Self::Failed(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncStateChanged {
    pub state: SyncState,
    pub last_synced_revision: Option<VaultRevision>,
    pub pending_local_changes: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountStatusChanged {
    pub account_id: AccountId,
    pub status: AccountStatus,
    pub role: AccountRole,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileFlagged {
    pub file_id: NodeId,
    pub reason: FlagReason,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryStatusChanged {
    pub copies_present: u8,
    pub copies_total: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultUnlockedEvent {
    pub vault_id: VaultId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationProgress {
    pub request_id: RequestId,
    pub kind: OperationKind,
    pub progress: Progress,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", content = "payload")]
pub enum GlobalEvent {
    SyncStateChanged(SyncStateChanged),
    AccountStatusChanged(AccountStatusChanged),
    FileFlagged(FileFlagged),
    RecoveryStatusChanged(RecoveryStatusChanged),
    VaultLocked,
    VaultUnlocked(VaultUnlockedEvent),
    OperationProgress(OperationProgress),
}

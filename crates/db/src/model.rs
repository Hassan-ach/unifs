use serde::{Deserialize, Serialize};
use types::{
    AccountId, AccountRecord, DeviceId, EnvelopeRevision, NodeId, NodeRecord, PartRecord,
    PendingVaultOpSummary, RequestId, RotationScope, StorageConfig, Timestamp, VaultId,
    VaultRevision,
};

use crate::error::Error;

pub const JOURNAL_RETAINED_ROWS: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JournalKind {
    VaultApply,
    Rebuild,
    Upload,
    Delete,
    Migration,
    PasswordChange,
    VaultKeyRotation,
    RecoverySetReplacement,
    MasterAccountMove,
}

impl JournalKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::VaultApply => "vault_apply",
            Self::Rebuild => "rebuild",
            Self::Upload => "upload",
            Self::Delete => "delete",
            Self::Migration => "migration",
            Self::PasswordChange => "password_change",
            Self::VaultKeyRotation => "vault_key_rotation",
            Self::RecoverySetReplacement => "recovery_set_replacement",
            Self::MasterAccountMove => "master_account_move",
        }
    }

    pub(crate) fn from_wire(value: &str) -> Result<Self, Error> {
        match value {
            "vault_apply" => Ok(Self::VaultApply),
            "rebuild" => Ok(Self::Rebuild),
            "upload" => Ok(Self::Upload),
            "delete" => Ok(Self::Delete),
            "migration" => Ok(Self::Migration),
            "password_change" => Ok(Self::PasswordChange),
            "vault_key_rotation" => Ok(Self::VaultKeyRotation),
            "recovery_set_replacement" => Ok(Self::RecoverySetReplacement),
            "master_account_move" => Ok(Self::MasterAccountMove),
            _ => Err(Error::meta_invalid()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JournalState {
    Pending,
    Applied,
    Failed,
}

impl JournalState {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Applied => "applied",
            Self::Failed => "failed",
        }
    }

    pub(crate) fn from_wire(value: &str) -> Result<Self, Error> {
        match value {
            "pending" => Ok(Self::Pending),
            "applied" => Ok(Self::Applied),
            "failed" => Ok(Self::Failed),
            _ => Err(Error::meta_invalid()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalEntry {
    pub operation_id: RequestId,
    pub kind: JournalKind,
    pub state: JournalState,
    pub payload: Vec<u8>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeRow {
    pub record: NodeRecord,
    pub thumb_ref: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub node_id: NodeId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThumbnailAsset {
    pub node_id: NodeId,
    pub thumb_ref: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApplyOutcome {
    pub thumbnail: Option<ThumbnailAsset>,
    pub removed_thumbnail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RebuildOutcome {
    pub local_revision: VaultRevision,
    pub applied_records: usize,
    pub thumbnails: Vec<ThumbnailAsset>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Projection {
    pub vault_id: Option<VaultId>,
    pub local_revision: VaultRevision,
    pub storage_config: Option<StorageConfig>,
    pub pending_ops: Vec<PendingVaultOpSummary>,
    pub accounts: Vec<AccountRecord>,
    pub nodes: Vec<NodeRow>,
    pub parts: Vec<PartRecord>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncState {
    pub remote_revision: Option<VaultRevision>,
    pub last_poll: Option<Timestamp>,
    pub envelope_revision: Option<EnvelopeRevision>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reservation {
    pub transaction_id: RequestId,
    pub account_id: AccountId,
    pub reserved_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RotationMarker {
    pub scope: RotationScope,
    pub device_id: DeviceId,
    pub started_at: Timestamp,
}

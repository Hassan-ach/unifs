use serde::{Deserialize, Serialize};

use crate::config::StorageConfig;
use crate::enums::{AccountRole, NodeKind, PendingVaultOpKind};
use crate::error::Error;
use crate::id::{AccountId, DeviceId, PendingOpId, VaultId};
use crate::scalar::{KeyVersion, VaultFormatVersion, VaultRevision};
use crate::serde_uuid;
use crate::time::Timestamp;
use crate::validate::ValidateShape;

use super::{AccountRecord, NodeRecord, PartRecord};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingVaultOpSummary {
    #[serde(with = "serde_uuid")]
    pub op_id: PendingOpId,
    pub kind: PendingVaultOpKind,
    pub started_by_device: DeviceId,
    pub started_at: Timestamp,
    pub subject_account_id: Option<AccountId>,
    pub note: Option<String>,
}

impl ValidateShape for PendingVaultOpSummary {
    fn validate_shape(&self) -> Result<(), Error> {
        self.started_at.validate_in("pending", "started_at")?;
        if let Some(ref note) = self.note {
            if note.len() > 128 {
                return Err(Error::validate("pending", "note"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotPayload {
    pub vault_id: VaultId,
    pub format_version: VaultFormatVersion,
    pub revision: VaultRevision,
    pub vault_key_version: KeyVersion,
    pub created_at: Timestamp,
    pub accounts: Vec<AccountRecord>,
    pub nodes: Vec<NodeRecord>,
    pub parts: Vec<PartRecord>,
    pub storage_config: StorageConfig,
    pub pending_ops: Vec<PendingVaultOpSummary>,
}

fn validate_snapshot_accounts(accounts: &[AccountRecord]) -> Result<(), Error> {
    let mut masters = 0u32;
    let mut seen_accounts = std::collections::HashSet::new();
    for account in accounts {
        account.validate_shape()?;
        if !seen_accounts.insert(account.account_id) {
            return Err(Error::validate("snapshot", "accounts"));
        }
        if account.role == AccountRole::Master {
            masters += 1;
        }
    }
    if masters != 1 {
        return Err(Error::validate("snapshot", "accounts"));
    }
    Ok(())
}

fn validate_snapshot_nodes(nodes: &[NodeRecord]) -> Result<(), Error> {
    let mut roots = 0u32;
    let mut seen_nodes = std::collections::HashSet::new();
    for node in nodes {
        node.validate_shape()?;
        if !seen_nodes.insert(node.node_id) {
            return Err(Error::validate("snapshot", "nodes"));
        }
        if node.parent_id.is_none() {
            roots += 1;
            if node.kind != NodeKind::Folder {
                return Err(Error::validate("snapshot", "nodes"));
            }
        }
    }
    if roots != 1 {
        return Err(Error::validate("snapshot", "nodes"));
    }
    Ok(())
}

fn validate_snapshot_pending(pending_ops: &[PendingVaultOpSummary]) -> Result<(), Error> {
    let mut seen_pending = std::collections::HashSet::new();
    for pending in pending_ops {
        pending.validate_shape()?;
        if !seen_pending.insert(pending.op_id) {
            return Err(Error::validate("snapshot", "pending_ops"));
        }
    }
    Ok(())
}

impl ValidateShape for SnapshotPayload {
    fn validate_shape(&self) -> Result<(), Error> {
        self.format_version.validate_in("snapshot", "format_version")?;
        self.vault_key_version.validate_in("snapshot", "vault_key_version")?;
        self.created_at.validate_in("snapshot", "created_at")?;
        self.storage_config.validate_shape()?;
        validate_snapshot_accounts(&self.accounts)?;
        validate_snapshot_nodes(&self.nodes)?;
        for part in &self.parts {
            part.validate_shape()?;
        }
        validate_snapshot_pending(&self.pending_ops)
    }
}

//! Vault operation variants (specs/unifs-types.md §5.12).

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config::StorageConfigPatch;
use crate::enums::RotationScope;
use crate::error::Error;
use crate::id::{AccountId, FileId, NodeId};
use crate::records::{
    AccountRecord, AccountRecordPatch, NodeRecord, NodeRecordPatch, PartRecord,
    PendingVaultOpSummary, THUMBNAIL_MAX_BYTES,
};
use crate::serde_uuid;
use crate::validate::ValidateShape;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "PascalCase")]
pub enum VaultOp {
    AccountAdded {
        record: AccountRecord,
    },
    AccountUpdated {
        account_id: AccountId,
        patch: AccountRecordPatch,
    },
    AccountRemoved {
        account_id: AccountId,
    },
    NodeCreated {
        record: NodeRecord,
    },
    NodeUpdated {
        node_id: NodeId,
        patch: NodeRecordPatch,
    },
    NodeMoved {
        node_id: NodeId,
        new_parent_id: NodeId,
    },
    NodeDeleted {
        node_id: NodeId,
    },
    PartsSet {
        file_id: FileId,
        parts: Vec<PartRecord>,
    },
    ThumbnailSet {
        node_id: NodeId,
        #[serde(with = "crate::serde_byte_vec::option")]
        inline_thumbnail: Option<Vec<u8>>,
    },
    ConfigChanged {
        patch: StorageConfigPatch,
    },
    PendingOpSet {
        summary: PendingVaultOpSummary,
    },
    PendingOpCleared {
        #[serde(with = "serde_uuid")]
        op_id: Uuid,
    },
    RotationStarted {
        scope: RotationScope,
        device_id: crate::id::DeviceId,
    },
    RotationFinished {
        scope: RotationScope,
    },
}

impl VaultOp {
    pub fn affected_node_ids(&self) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut push = |id: NodeId| {
            if !out.contains(&id) {
                out.push(id);
            }
        };
        match self {
            VaultOp::NodeCreated { record } => push(record.node_id),
            VaultOp::NodeUpdated { node_id, .. } => push(*node_id),
            VaultOp::NodeMoved { node_id, .. } => push(*node_id),
            VaultOp::NodeDeleted { node_id } => push(*node_id),
            VaultOp::PartsSet { file_id, .. } => push(*file_id),
            VaultOp::ThumbnailSet { node_id, .. } => push(*node_id),
            _ => {}
        }
        out
    }

    pub fn affected_account_ids(&self) -> Vec<AccountId> {
        let mut out = Vec::new();
        let mut push = |id: AccountId| {
            if !out.contains(&id) {
                out.push(id);
            }
        };
        match self {
            VaultOp::AccountAdded { record } => push(record.account_id),
            VaultOp::AccountUpdated { account_id, .. } => push(*account_id),
            VaultOp::AccountRemoved { account_id } => push(*account_id),
            VaultOp::PartsSet { parts, .. } => {
                for p in parts {
                    push(p.account_id);
                }
            }
            VaultOp::PendingOpSet { summary } => {
                if let Some(id) = summary.subject_account_id {
                    push(id);
                }
            }
            _ => {}
        }
        out
    }
}

impl ValidateShape for VaultOp {
    fn validate_shape(&self) -> Result<(), Error> {
        match self {
            VaultOp::AccountAdded { record } => record.validate_shape(),
            VaultOp::AccountUpdated { account_id: _, patch } => {
                if !patch.has_change() {
                    return Err(Error::validate("vault_op", "account_updated"));
                }
                if let Some(ref s) = patch.display_identifier {
                    if s.is_empty() || s.len() > 320 {
                        return Err(Error::validate("vault_op", "display_identifier"));
                    }
                }
                Ok(())
            }
            VaultOp::AccountRemoved { .. } => Ok(()),
            VaultOp::NodeCreated { record } => record.validate_shape(),
            VaultOp::NodeUpdated { node_id: _, patch } => {
                if !patch.has_change() {
                    return Err(Error::validate("vault_op", "node_updated"));
                }
                if let Some(ref name) = patch.name {
                    if name.is_empty() || name.chars().count() > crate::records::NAME_MAX_SCALARS {
                        return Err(Error::validate("vault_op", "name"));
                    }
                }
                Ok(())
            }
            VaultOp::NodeMoved { new_parent_id, .. } => {
                let _ = new_parent_id;
                Ok(())
            }
            VaultOp::NodeDeleted { .. } => Ok(()),
            VaultOp::PartsSet { parts, .. } => {
                for p in parts {
                    p.validate_shape()?;
                }
                Ok(())
            }
            VaultOp::ThumbnailSet { inline_thumbnail, .. } => {
                if let Some(ref bytes) = inline_thumbnail {
                    if bytes.len() > THUMBNAIL_MAX_BYTES {
                        return Err(Error::validate("vault_op", "inline_thumbnail"));
                    }
                }
                Ok(())
            }
            VaultOp::ConfigChanged { patch } => {
                if patch.is_empty() {
                    return Err(Error::validate("vault_op", "config_changed"));
                }
                if let Some(v) = patch.vault_format_version {
                    v.validate_shape()?;
                }
                if let Some(size) = patch.container_segment_size_bytes {
                    if size == 0 || size > 16_777_216 {
                        return Err(Error::validate("vault_op", "container_segment_size_bytes"));
                    }
                }
                Ok(())
            }
            VaultOp::PendingOpSet { summary } => summary.validate_shape(),
            VaultOp::PendingOpCleared { .. } => Ok(()),
            VaultOp::RotationStarted { scope, .. } => {
                let _ = scope;
                Ok(())
            }
            VaultOp::RotationFinished { scope } => {
                let _ = scope;
                Ok(())
            }
        }
    }
}

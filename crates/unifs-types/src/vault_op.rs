//! Vault operation variants (specs/unifs-types.md §5.12).

use std::collections::HashSet;
use std::hash::Hash;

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

/// One mutation applied while replaying a change record (spec §5.12).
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

fn push_first<T>(seen: &mut HashSet<T>, out: &mut Vec<T>, id: T)
where
    T: Copy + Eq + Hash,
{
    if seen.insert(id) {
        out.push(id);
    }
}

impl VaultOp {
    /// Node ids touched by this op, first-seen order, duplicates removed (spec §4.5).
    #[must_use]
    pub fn affected_node_ids(&self) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        match self {
            VaultOp::AccountAdded { .. }
            | VaultOp::AccountUpdated { .. }
            | VaultOp::AccountRemoved { .. }
            | VaultOp::ConfigChanged { .. }
            | VaultOp::PendingOpSet { .. }
            | VaultOp::PendingOpCleared { .. }
            | VaultOp::RotationStarted { .. }
            | VaultOp::RotationFinished { .. } => {}
            VaultOp::NodeCreated { record } => push_first(&mut seen, &mut out, record.node_id),
            VaultOp::NodeUpdated { node_id, .. }
            | VaultOp::NodeMoved { node_id, .. }
            | VaultOp::NodeDeleted { node_id }
            | VaultOp::ThumbnailSet { node_id, .. } => push_first(&mut seen, &mut out, *node_id),
            VaultOp::PartsSet { file_id, .. } => push_first(&mut seen, &mut out, *file_id),
        }
        out
    }

    /// Account ids touched by this op, first-seen order, duplicates removed (spec §4.5).
    #[must_use]
    pub fn affected_account_ids(&self) -> Vec<AccountId> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        match self {
            VaultOp::NodeCreated { .. }
            | VaultOp::NodeUpdated { .. }
            | VaultOp::NodeMoved { .. }
            | VaultOp::NodeDeleted { .. }
            | VaultOp::ThumbnailSet { .. }
            | VaultOp::ConfigChanged { .. }
            | VaultOp::PendingOpCleared { .. }
            | VaultOp::RotationStarted { .. }
            | VaultOp::RotationFinished { .. } => {}
            VaultOp::AccountAdded { record } => {
                push_first(&mut seen, &mut out, record.account_id);
            }
            VaultOp::AccountUpdated { account_id, .. } | VaultOp::AccountRemoved { account_id } => {
                push_first(&mut seen, &mut out, *account_id);
            }
            VaultOp::PartsSet { parts, .. } => {
                for part in parts {
                    push_first(&mut seen, &mut out, part.account_id);
                }
            }
            VaultOp::PendingOpSet { summary } => {
                if let Some(id) = summary.subject_account_id {
                    push_first(&mut seen, &mut out, id);
                }
            }
        }
        out
    }
}

fn validate_nonempty_patch<T: ValidateShape>(
    has_change: bool,
    field: &'static str,
    patch: &T,
) -> Result<(), Error> {
    if !has_change {
        return Err(Error::validate("vault_op", field));
    }
    patch.validate_shape()
}

fn validate_parts(parts: &[PartRecord]) -> Result<(), Error> {
    for part in parts {
        part.validate_shape()?;
    }
    Ok(())
}

fn validate_thumbnail(inline_thumbnail: &Option<Vec<u8>>) -> Result<(), Error> {
    if let Some(bytes) = inline_thumbnail {
        if bytes.len() > THUMBNAIL_MAX_BYTES {
            return Err(Error::validate("vault_op", "inline_thumbnail"));
        }
    }
    Ok(())
}

fn validate_config_patch(patch: &StorageConfigPatch) -> Result<(), Error> {
    if patch.is_empty() {
        return Err(Error::validate("vault_op", "config_changed"));
    }
    if let Some(version) = patch.vault_format_version {
        version.validate_shape()?;
    }
    if let Some(size) = patch.container_segment_size_bytes {
        if size == 0 || size > 16_777_216 {
            return Err(Error::validate("vault_op", "container_segment_size_bytes"));
        }
    }
    Ok(())
}

impl ValidateShape for VaultOp {
    fn validate_shape(&self) -> Result<(), Error> {
        match self {
            VaultOp::AccountAdded { record } => record.validate_shape(),
            VaultOp::AccountUpdated { patch, .. } => {
                validate_nonempty_patch(patch.has_change(), "account_updated", patch)
            }
            VaultOp::AccountRemoved { .. } | VaultOp::NodeDeleted { .. } => Ok(()),
            VaultOp::NodeCreated { record } => record.validate_shape(),
            VaultOp::NodeUpdated { patch, .. } => {
                validate_nonempty_patch(patch.has_change(), "node_updated", patch)
            }
            VaultOp::NodeMoved { .. } => Ok(()),
            VaultOp::PartsSet { parts, .. } => validate_parts(parts),
            VaultOp::ThumbnailSet { inline_thumbnail, .. } => validate_thumbnail(inline_thumbnail),
            VaultOp::ConfigChanged { patch } => validate_config_patch(patch),
            VaultOp::PendingOpSet { summary } => summary.validate_shape(),
            VaultOp::PendingOpCleared { .. } => Ok(()),
            VaultOp::RotationStarted { .. } | VaultOp::RotationFinished { .. } => Ok(()),
        }
    }
}

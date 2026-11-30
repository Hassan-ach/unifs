use types::{AccountId, ChangeRecordHeader, NodeId, VaultOp};
use vault::VaultState;

use crate::error::Error;

mod apply;
mod tree;

use tree::{RemoteTouch, Tree};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RebaseConflictReason {
    SameNode,
    SameAccount,
    AccountExists,
    MoveIntoDeletedFolder,
    MissingParent,
    ParentNotFolder,
    Cycle,
    NodeMissing,
    NodeExists,
    NotAFile,
    FolderNotEmpty,
    AccountMissing,
    AccountInUse,
    ConfigField,
    SamePending,
    PendingMissing,
    Rotation,
    Root,
    NameTooLong,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RebaseConflict {
    pub operation_index: usize,
    pub reason: RebaseConflictReason,
    pub node_id: Option<NodeId>,
    pub account_id: Option<AccountId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RebasePlan {
    pub operations: Vec<VaultOp>,
    pub conflicts: Vec<RebaseConflict>,
}

impl RebasePlan {
    #[must_use]
    pub fn is_mergeable(&self) -> bool {
        self.conflicts.is_empty()
    }
}

pub fn rebase(
    local_operations: &[VaultOp],
    winner: &ChangeRecordHeader,
    state_after_winner: &VaultState,
) -> Result<RebasePlan, Error> {
    let remote = collect_remote(winner);
    let mut tree = Tree::from_state(state_after_winner);
    let mut operations = Vec::new();
    let mut conflicts = Vec::new();

    for (index, operation) in local_operations.iter().enumerate() {
        apply_local(
            index,
            operation,
            &remote,
            state_after_winner,
            &mut tree,
            &mut operations,
            &mut conflicts,
        )?;
    }

    if conflicts.is_empty() {
        Ok(RebasePlan { operations, conflicts })
    } else {
        Ok(RebasePlan { operations: Vec::new(), conflicts })
    }
}

fn collect_remote(winner: &ChangeRecordHeader) -> RemoteTouch {
    let mut remote = RemoteTouch::default();
    for operation in &winner.operations {
        match operation {
            VaultOp::NodeCreated { record } => {
                remote.nodes.insert(record.node_id);
            }
            VaultOp::NodeUpdated { node_id, .. }
            | VaultOp::NodeMoved { node_id, .. }
            | VaultOp::ThumbnailSet { node_id, .. } => {
                remote.nodes.insert(*node_id);
            }
            VaultOp::NodeDeleted { node_id } => {
                remote.nodes.insert(*node_id);
                remote.deleted_nodes.insert(*node_id);
            }
            VaultOp::PartsSet { file_id, .. } => {
                remote.nodes.insert(*file_id);
            }
            VaultOp::AccountAdded { record } => {
                remote.accounts.insert(record.account_id);
            }
            VaultOp::AccountUpdated { account_id, .. } | VaultOp::AccountRemoved { account_id } => {
                remote.accounts.insert(*account_id);
            }
            VaultOp::ConfigChanged { patch } => {
                remote.config_fields |= config_mask(patch);
            }
            VaultOp::PendingOpSet { summary } => {
                remote.pending.insert(summary.op_id.to_string());
            }
            VaultOp::PendingOpCleared { op_id } => {
                remote.pending.insert(op_id.to_string());
            }
            VaultOp::RotationStarted { .. } | VaultOp::RotationFinished { .. } => {}
        }
    }
    remote
}

pub(super) fn config_mask(patch: &types::StorageConfigPatch) -> u8 {
    let mut mask = 0u8;
    if patch.vault_format_version.is_some() {
        mask |= 1;
    }
    if patch.encryption_default.is_some() {
        mask |= 2;
    }
    if patch.container_segment_size_bytes.is_some() {
        mask |= 4;
    }
    mask
}

use apply::apply_local;

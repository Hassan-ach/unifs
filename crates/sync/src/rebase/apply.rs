use std::collections::BTreeSet;

use types::{AccountId, NodeId, NodeKind, VaultOp};
use vault::VaultState;

use crate::error::Error;
use crate::name::next_free_name;

use super::tree::{PlannedNode, RemoteTouch, Tree};
use super::{config_mask, RebaseConflict, RebaseConflictReason};

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_local(
    index: usize,
    operation: &VaultOp,
    remote: &RemoteTouch,
    state: &VaultState,
    tree: &mut Tree,
    operations: &mut Vec<VaultOp>,
    conflicts: &mut Vec<RebaseConflict>,
) -> Result<(), Error> {
    match operation {
        VaultOp::NodeCreated { record } => {
            if remote.nodes.contains(&record.node_id) {
                conflicts.push(node_conflict(
                    index,
                    RebaseConflictReason::SameNode,
                    record.node_id,
                ));
                return Ok(());
            }
            if tree.contains(record.node_id) {
                conflicts.push(node_conflict(
                    index,
                    RebaseConflictReason::NodeExists,
                    record.node_id,
                ));
                return Ok(());
            }
            let Some(parent) = record.parent_id else {
                conflicts.push(node_conflict(index, RebaseConflictReason::Root, record.node_id));
                return Ok(());
            };
            if let Some(reason) = parent_problem(remote, tree, parent) {
                conflicts.push(node_conflict(index, reason, record.node_id));
                return Ok(());
            }
            let desired = record.name.clone();
            let chosen = choose_name(desired, &tree.names_in(Some(parent), None))?;
            let Some(name) = chosen else {
                conflicts.push(node_conflict(
                    index,
                    RebaseConflictReason::NameTooLong,
                    record.node_id,
                ));
                return Ok(());
            };
            let mut adjusted = record.clone();
            adjusted.name = name.clone();
            tree.insert(
                record.node_id,
                PlannedNode { parent: Some(parent), kind: record.kind, name },
            );
            operations.push(VaultOp::NodeCreated { record: adjusted });
        }
        VaultOp::NodeUpdated { node_id, patch } => {
            if remote.nodes.contains(node_id) {
                conflicts.push(node_conflict(index, RebaseConflictReason::SameNode, *node_id));
                return Ok(());
            }
            if !tree.contains(*node_id) {
                conflicts.push(node_conflict(index, RebaseConflictReason::NodeMissing, *node_id));
                return Ok(());
            }
            let mut adjusted = patch.clone();
            if let Some(desired) = &patch.name {
                let parent = tree.parent_of(*node_id);
                let chosen = choose_name(desired.clone(), &tree.names_in(parent, Some(*node_id)))?;
                let Some(name) = chosen else {
                    conflicts.push(node_conflict(
                        index,
                        RebaseConflictReason::NameTooLong,
                        *node_id,
                    ));
                    return Ok(());
                };
                tree.set_name(*node_id, name.clone());
                adjusted.name = Some(name);
            }
            operations.push(VaultOp::NodeUpdated { node_id: *node_id, patch: adjusted });
        }
        VaultOp::NodeMoved { node_id, new_parent_id } => {
            if remote.nodes.contains(node_id) {
                conflicts.push(node_conflict(index, RebaseConflictReason::SameNode, *node_id));
                return Ok(());
            }
            if !tree.contains(*node_id) {
                conflicts.push(node_conflict(index, RebaseConflictReason::NodeMissing, *node_id));
                return Ok(());
            }
            if tree.parent_of(*node_id).is_none() {
                conflicts.push(node_conflict(index, RebaseConflictReason::Root, *node_id));
                return Ok(());
            }
            if let Some(reason) = parent_problem(remote, tree, *new_parent_id) {
                conflicts.push(node_conflict(index, reason, *node_id));
                return Ok(());
            }
            if tree.target_is_inside(*new_parent_id, *node_id) {
                conflicts.push(node_conflict(index, RebaseConflictReason::Cycle, *node_id));
                return Ok(());
            }
            let desired = tree.name_of(*node_id).unwrap_or_default().to_owned();
            let chosen =
                choose_name(desired, &tree.names_in(Some(*new_parent_id), Some(*node_id)))?;
            let Some(name) = chosen else {
                conflicts.push(node_conflict(index, RebaseConflictReason::NameTooLong, *node_id));
                return Ok(());
            };
            if tree.name_of(*node_id) != Some(name.as_str()) {
                tree.set_name(*node_id, name.clone());
                operations.push(VaultOp::NodeUpdated {
                    node_id: *node_id,
                    patch: types::NodeRecordPatch { name: Some(name), ..Default::default() },
                });
            }
            tree.set_parent(*node_id, Some(*new_parent_id));
            operations
                .push(VaultOp::NodeMoved { node_id: *node_id, new_parent_id: *new_parent_id });
        }
        VaultOp::NodeDeleted { node_id } => {
            if remote.nodes.contains(node_id) {
                conflicts.push(node_conflict(index, RebaseConflictReason::SameNode, *node_id));
                return Ok(());
            }
            let Some(kind) = tree.kind_of(*node_id) else {
                conflicts.push(node_conflict(index, RebaseConflictReason::NodeMissing, *node_id));
                return Ok(());
            };
            if tree.parent_of(*node_id).is_none() {
                conflicts.push(node_conflict(index, RebaseConflictReason::Root, *node_id));
                return Ok(());
            }
            if kind == NodeKind::Folder && tree.child_count(*node_id) > 0 {
                conflicts.push(node_conflict(
                    index,
                    RebaseConflictReason::FolderNotEmpty,
                    *node_id,
                ));
                return Ok(());
            }
            tree.remove(*node_id);
            operations.push(operation.clone());
        }
        VaultOp::PartsSet { file_id, .. } => {
            if remote.nodes.contains(file_id) {
                conflicts.push(node_conflict(index, RebaseConflictReason::SameNode, *file_id));
                return Ok(());
            }
            match tree.kind_of(*file_id) {
                None => {
                    conflicts.push(node_conflict(
                        index,
                        RebaseConflictReason::NodeMissing,
                        *file_id,
                    ));
                    return Ok(());
                }
                Some(NodeKind::Folder) => {
                    conflicts.push(node_conflict(index, RebaseConflictReason::NotAFile, *file_id));
                    return Ok(());
                }
                Some(NodeKind::File) => {}
            }
            operations.push(operation.clone());
        }
        VaultOp::ThumbnailSet { node_id, .. } => {
            if remote.nodes.contains(node_id) {
                conflicts.push(node_conflict(index, RebaseConflictReason::SameNode, *node_id));
                return Ok(());
            }
            if !tree.contains(*node_id) {
                conflicts.push(node_conflict(index, RebaseConflictReason::NodeMissing, *node_id));
                return Ok(());
            }
            operations.push(operation.clone());
        }
        VaultOp::AccountAdded { record } => {
            if remote.accounts.contains(&record.account_id) {
                conflicts.push(account_conflict(
                    index,
                    RebaseConflictReason::SameAccount,
                    record.account_id,
                ));
                return Ok(());
            }
            if state.accounts().contains_key(&record.account_id) {
                conflicts.push(account_conflict(
                    index,
                    RebaseConflictReason::AccountExists,
                    record.account_id,
                ));
                return Ok(());
            }
            operations.push(operation.clone());
        }
        VaultOp::AccountUpdated { account_id, .. } => {
            if remote.accounts.contains(account_id) {
                conflicts.push(account_conflict(
                    index,
                    RebaseConflictReason::SameAccount,
                    *account_id,
                ));
                return Ok(());
            }
            if !state.accounts().contains_key(account_id) {
                conflicts.push(account_conflict(
                    index,
                    RebaseConflictReason::AccountMissing,
                    *account_id,
                ));
                return Ok(());
            }
            operations.push(operation.clone());
        }
        VaultOp::AccountRemoved { account_id } => {
            if remote.accounts.contains(account_id) {
                conflicts.push(account_conflict(
                    index,
                    RebaseConflictReason::SameAccount,
                    *account_id,
                ));
                return Ok(());
            }
            if !state.accounts().contains_key(account_id) {
                conflicts.push(account_conflict(
                    index,
                    RebaseConflictReason::AccountMissing,
                    *account_id,
                ));
                return Ok(());
            }
            if state.parts().values().flatten().any(|part| part.account_id == *account_id) {
                conflicts.push(account_conflict(
                    index,
                    RebaseConflictReason::AccountInUse,
                    *account_id,
                ));
                return Ok(());
            }
            operations.push(operation.clone());
        }
        VaultOp::ConfigChanged { patch } => {
            let mask = config_mask(patch);
            if mask & remote.config_fields != 0 {
                conflicts.push(RebaseConflict {
                    operation_index: index,
                    reason: RebaseConflictReason::ConfigField,
                    node_id: None,
                    account_id: None,
                });
                return Ok(());
            }
            operations.push(operation.clone());
        }
        VaultOp::PendingOpSet { summary } => {
            if remote.pending.contains(&summary.op_id.to_string()) {
                conflicts.push(pending_conflict(index, RebaseConflictReason::SamePending));
                return Ok(());
            }
            operations.push(operation.clone());
        }
        VaultOp::PendingOpCleared { op_id } => {
            if remote.pending.contains(&op_id.to_string()) {
                conflicts.push(pending_conflict(index, RebaseConflictReason::SamePending));
                return Ok(());
            }
            if !state.pending_ops().contains_key(op_id) {
                conflicts.push(pending_conflict(index, RebaseConflictReason::PendingMissing));
                return Ok(());
            }
            operations.push(operation.clone());
        }
        VaultOp::RotationStarted { .. } | VaultOp::RotationFinished { .. } => {
            conflicts.push(RebaseConflict {
                operation_index: index,
                reason: RebaseConflictReason::Rotation,
                node_id: None,
                account_id: None,
            });
        }
    }
    Ok(())
}

fn choose_name(desired: String, taken: &BTreeSet<String>) -> Result<Option<String>, Error> {
    if !taken.contains(&desired) {
        return Ok(Some(desired));
    }
    match next_free_name(&desired, |candidate| taken.contains(candidate)) {
        Ok(name) => Ok(Some(name)),
        Err(error) if error.is_name_too_long() => Ok(None),
        Err(error) => Err(error),
    }
}

fn parent_problem(
    remote: &RemoteTouch,
    tree: &Tree,
    parent: NodeId,
) -> Option<RebaseConflictReason> {
    match tree.kind_of(parent) {
        None if remote.deleted_nodes.contains(&parent) => {
            Some(RebaseConflictReason::MoveIntoDeletedFolder)
        }
        None => Some(RebaseConflictReason::MissingParent),
        Some(NodeKind::File) => Some(RebaseConflictReason::ParentNotFolder),
        Some(NodeKind::Folder) => None,
    }
}

fn node_conflict(index: usize, reason: RebaseConflictReason, node_id: NodeId) -> RebaseConflict {
    RebaseConflict { operation_index: index, reason, node_id: Some(node_id), account_id: None }
}

fn account_conflict(
    index: usize,
    reason: RebaseConflictReason,
    account_id: AccountId,
) -> RebaseConflict {
    RebaseConflict { operation_index: index, reason, node_id: None, account_id: Some(account_id) }
}

fn pending_conflict(index: usize, reason: RebaseConflictReason) -> RebaseConflict {
    RebaseConflict { operation_index: index, reason, node_id: None, account_id: None }
}

use std::collections::{BTreeMap, BTreeSet};

use unifs_types::{AccountId, ChangeRecordHeader, NodeId, NodeKind, VaultOp};
use unifs_vault::VaultState;

use crate::error::Error;
use crate::name::next_free_name;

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

#[derive(Default)]
struct RemoteTouch {
    nodes: BTreeSet<NodeId>,
    deleted_nodes: BTreeSet<NodeId>,
    accounts: BTreeSet<AccountId>,
    config_fields: u8,
    pending: BTreeSet<String>,
    rotation: bool,
}

#[derive(Clone)]
struct PlannedNode {
    parent: Option<NodeId>,
    kind: NodeKind,
    name: String,
}

struct Tree {
    nodes: BTreeMap<NodeId, PlannedNode>,
}

impl Tree {
    fn from_state(state: &VaultState) -> Self {
        let nodes = state
            .nodes()
            .iter()
            .map(|(id, record)| {
                (
                    *id,
                    PlannedNode {
                        parent: record.parent_id,
                        kind: record.kind,
                        name: record.name.clone(),
                    },
                )
            })
            .collect();
        Self { nodes }
    }

    fn contains(&self, id: NodeId) -> bool {
        self.nodes.contains_key(&id)
    }

    fn parent_of(&self, id: NodeId) -> Option<NodeId> {
        self.nodes.get(&id).and_then(|node| node.parent)
    }

    fn kind_of(&self, id: NodeId) -> Option<NodeKind> {
        self.nodes.get(&id).map(|node| node.kind)
    }

    fn name_of(&self, id: NodeId) -> Option<&str> {
        self.nodes.get(&id).map(|node| node.name.as_str())
    }

    fn insert(&mut self, id: NodeId, node: PlannedNode) {
        self.nodes.insert(id, node);
    }

    fn remove(&mut self, id: NodeId) {
        self.nodes.remove(&id);
    }

    fn set_parent(&mut self, id: NodeId, parent: Option<NodeId>) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.parent = parent;
        }
    }

    fn set_name(&mut self, id: NodeId, name: String) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.name = name;
        }
    }

    fn names_in(&self, parent: Option<NodeId>, excluding: Option<NodeId>) -> BTreeSet<String> {
        self.nodes
            .iter()
            .filter(|(id, node)| node.parent == parent && Some(**id) != excluding)
            .map(|(_, node)| node.name.clone())
            .collect()
    }

    fn child_count(&self, id: NodeId) -> usize {
        self.nodes.values().filter(|node| node.parent == Some(id)).count()
    }

    fn target_is_inside(&self, target: NodeId, node: NodeId) -> bool {
        let mut current = Some(target);
        let mut seen = BTreeSet::new();
        while let Some(candidate) = current {
            if candidate == node {
                return true;
            }
            if !seen.insert(candidate) {
                return true;
            }
            current = self.parent_of(candidate);
        }
        false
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
            VaultOp::RotationStarted { .. } | VaultOp::RotationFinished { .. } => {
                remote.rotation = true;
            }
        }
    }
    remote
}

fn config_mask(patch: &unifs_types::StorageConfigPatch) -> u8 {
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

#[allow(clippy::too_many_arguments)]
fn apply_local(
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
                    patch: unifs_types::NodeRecordPatch { name: Some(name), ..Default::default() },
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

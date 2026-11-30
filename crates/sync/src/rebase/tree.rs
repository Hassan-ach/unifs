use std::collections::{BTreeMap, BTreeSet};

use types::{AccountId, NodeId, NodeKind};
use vault::VaultState;

#[derive(Default)]
pub(super) struct RemoteTouch {
    pub(super) nodes: BTreeSet<NodeId>,
    pub(super) deleted_nodes: BTreeSet<NodeId>,
    pub(super) accounts: BTreeSet<AccountId>,
    pub(super) config_fields: u8,
    pub(super) pending: BTreeSet<String>,
}

#[derive(Clone)]
pub(super) struct PlannedNode {
    pub(super) parent: Option<NodeId>,
    pub(super) kind: NodeKind,
    pub(super) name: String,
}

pub(super) struct Tree {
    pub(super) nodes: BTreeMap<NodeId, PlannedNode>,
}

impl Tree {
    pub(super) fn from_state(state: &VaultState) -> Self {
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

    pub(super) fn contains(&self, id: NodeId) -> bool {
        self.nodes.contains_key(&id)
    }

    pub(super) fn parent_of(&self, id: NodeId) -> Option<NodeId> {
        self.nodes.get(&id).and_then(|node| node.parent)
    }

    pub(super) fn kind_of(&self, id: NodeId) -> Option<NodeKind> {
        self.nodes.get(&id).map(|node| node.kind)
    }

    pub(super) fn name_of(&self, id: NodeId) -> Option<&str> {
        self.nodes.get(&id).map(|node| node.name.as_str())
    }

    pub(super) fn insert(&mut self, id: NodeId, node: PlannedNode) {
        self.nodes.insert(id, node);
    }

    pub(super) fn remove(&mut self, id: NodeId) {
        self.nodes.remove(&id);
    }

    pub(super) fn set_parent(&mut self, id: NodeId, parent: Option<NodeId>) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.parent = parent;
        }
    }

    pub(super) fn set_name(&mut self, id: NodeId, name: String) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.name = name;
        }
    }

    pub(super) fn names_in(
        &self,
        parent: Option<NodeId>,
        excluding: Option<NodeId>,
    ) -> BTreeSet<String> {
        self.nodes
            .iter()
            .filter(|(id, node)| node.parent == parent && Some(**id) != excluding)
            .map(|(_, node)| node.name.clone())
            .collect()
    }

    pub(super) fn child_count(&self, id: NodeId) -> usize {
        self.nodes.values().filter(|node| node.parent == Some(id)).count()
    }

    pub(super) fn target_is_inside(&self, target: NodeId, node: NodeId) -> bool {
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

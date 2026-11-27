use std::collections::BTreeMap;

use unifs_types::{NodeId, NodeKind, NodeRecord, ValidateShape};

use crate::error::Error;

#[derive(Clone, Debug)]
pub struct Tree {
    pub(crate) root: NodeId,
    pub(crate) nodes: BTreeMap<NodeId, NodeRecord>,
    pub(crate) child_names: BTreeMap<NodeId, BTreeMap<String, NodeId>>,
}

impl Tree {
    #[must_use = "a tree build error must be handled"]
    pub fn build(records: Vec<NodeRecord>) -> Result<Self, Error> {
        for record in &records {
            record.validate_shape().map_err(|_| Error::InvalidRecord)?;
        }

        let mut nodes = BTreeMap::new();
        for record in records {
            if nodes.insert(record.node_id, record).is_some() {
                return Err(Error::DuplicateNodeId);
            }
        }

        let root = single_root(&nodes)?;
        let root_node = nodes.get(&root).ok_or(Error::MissingRoot)?;
        if root_node.kind != NodeKind::Folder {
            return Err(Error::RootNotFolder);
        }

        let adjacency = build_adjacency(&nodes)?;
        if !all_nodes_reachable(root, &nodes, &adjacency) {
            return Err(Error::Cycle);
        }
        let child_names = build_child_names(&nodes)?;

        Ok(Self { root, nodes, child_names })
    }

    #[must_use]
    pub fn root_id(&self) -> NodeId {
        self.root
    }

    #[must_use]
    pub fn node(&self, node_id: NodeId) -> Option<&NodeRecord> {
        self.nodes.get(&node_id)
    }

    pub fn nodes(&self) -> impl Iterator<Item = &NodeRecord> {
        self.nodes.values()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    #[must_use = "a missing node must be handled"]
    pub fn path_ids(&self, node_id: NodeId) -> Result<Vec<NodeId>, Error> {
        let mut current = self.nodes.get(&node_id).ok_or(Error::NodeNotFound)?;
        let mut path = vec![current.node_id];
        while let Some(parent_id) = current.parent_id {
            current = self.nodes.get(&parent_id).ok_or(Error::MissingParent)?;
            path.push(current.node_id);
        }
        path.reverse();
        Ok(path)
    }

    #[must_use = "a missing node must be handled"]
    pub fn path_names(&self, node_id: NodeId) -> Result<Vec<String>, Error> {
        let ids = self.path_ids(node_id)?;
        let mut names = Vec::with_capacity(ids.len().saturating_sub(1));
        for id in ids.into_iter().skip(1) {
            let node = self.nodes.get(&id).ok_or(Error::NodeNotFound)?;
            names.push(node.name.clone());
        }
        Ok(names)
    }

    pub(crate) fn sibling_holds_name(&self, parent_id: NodeId, name: &str) -> bool {
        self.child_names.get(&parent_id).is_some_and(|children| children.contains_key(name))
    }

    pub(crate) fn is_in_subtree(&self, ancestor: NodeId, candidate: NodeId) -> bool {
        let mut current = Some(candidate);
        while let Some(id) = current {
            if id == ancestor {
                return true;
            }
            current = self.nodes.get(&id).and_then(|node| node.parent_id);
        }
        false
    }
}

fn single_root(nodes: &BTreeMap<NodeId, NodeRecord>) -> Result<NodeId, Error> {
    let mut roots = nodes.values().filter(|node| node.parent_id.is_none());
    let root = roots.next().ok_or(Error::MissingRoot)?;
    if roots.next().is_some() {
        return Err(Error::MultipleRoots);
    }
    Ok(root.node_id)
}

fn build_adjacency(
    nodes: &BTreeMap<NodeId, NodeRecord>,
) -> Result<BTreeMap<NodeId, Vec<NodeId>>, Error> {
    let mut adjacency: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
    for record in nodes.values() {
        let Some(parent_id) = record.parent_id else {
            continue;
        };
        if !nodes.contains_key(&parent_id) {
            return Err(Error::MissingParent);
        }
        adjacency.entry(parent_id).or_default().push(record.node_id);
    }
    Ok(adjacency)
}

fn build_child_names(
    nodes: &BTreeMap<NodeId, NodeRecord>,
) -> Result<BTreeMap<NodeId, BTreeMap<String, NodeId>>, Error> {
    let mut child_names: BTreeMap<NodeId, BTreeMap<String, NodeId>> = BTreeMap::new();
    for record in nodes.values() {
        let Some(parent_id) = record.parent_id else {
            continue;
        };
        let siblings = child_names.entry(parent_id).or_default();
        if siblings.insert(record.name.clone(), record.node_id).is_some() {
            return Err(Error::DuplicateSiblingName);
        }
    }
    Ok(child_names)
}

fn all_nodes_reachable(
    root: NodeId,
    nodes: &BTreeMap<NodeId, NodeRecord>,
    adjacency: &BTreeMap<NodeId, Vec<NodeId>>,
) -> bool {
    let mut stack = vec![root];
    let mut visited = 0usize;
    while let Some(id) = stack.pop() {
        visited += 1;
        if let Some(children) = adjacency.get(&id) {
            stack.extend(children.iter().copied());
        }
    }
    visited == nodes.len()
}

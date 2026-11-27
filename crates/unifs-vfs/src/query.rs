use unifs_types::{NodeId, NodeKind, NodeRecord};

use crate::error::Error;
use crate::request::SearchQuery;
use crate::result::NodeSummary;
use crate::tree::Tree;

impl Tree {
    #[must_use = "a list error must be handled"]
    pub fn list_children(&self, parent_id: NodeId) -> Result<Vec<NodeSummary>, Error> {
        let parent = self.nodes.get(&parent_id).ok_or(Error::NodeNotFound)?;
        if parent.kind != NodeKind::Folder {
            return Err(Error::ParentNotFolder);
        }

        let mut children = Vec::new();
        if let Some(names) = self.child_names.get(&parent_id) {
            for node_id in names.values() {
                let node = self.nodes.get(node_id).ok_or(Error::NodeNotFound)?;
                children.push(summarize(node));
            }
        }
        children.sort_by(|left, right| {
            left.name.cmp(&right.name).then_with(|| left.node_id.cmp(&right.node_id))
        });
        Ok(children)
    }

    #[must_use]
    pub fn search(&self, query: &SearchQuery) -> Vec<NodeSummary> {
        let mut results: Vec<_> = self
            .nodes
            .values()
            .filter(|node| node.node_id != self.root)
            .filter(|node| matches(query, node))
            .map(summarize)
            .collect();
        results.sort_by(|left, right| {
            left.name.cmp(&right.name).then_with(|| left.node_id.cmp(&right.node_id))
        });
        results
    }
}

fn matches(query: &SearchQuery, node: &NodeRecord) -> bool {
    let name_matches = query
        .name_contains
        .as_ref()
        .is_none_or(|needle| node.name.to_lowercase().contains(&needle.to_lowercase()));
    if !name_matches {
        return false;
    }
    if query.kind.is_some_and(|kind| node.kind != kind) {
        return false;
    }
    if query.status.is_some_and(|status| node.status != status) {
        return false;
    }
    query.mime_type.as_ref().is_none_or(|mime| {
        node.mime_type.as_ref().is_some_and(|value| value.to_lowercase() == mime.to_lowercase())
    })
}

fn summarize(node: &NodeRecord) -> NodeSummary {
    NodeSummary {
        node_id: node.node_id,
        parent_id: node.parent_id,
        kind: node.kind,
        name: node.name.clone(),
        status: node.status,
        mime_type: node.mime_type.clone(),
        size_bytes: node.size_bytes,
        stored_size_bytes: node.stored_size_bytes,
        created_at: node.created_at,
        modified_at: node.modified_at,
    }
}

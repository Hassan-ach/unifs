use unifs_types::{NodeId, NodeKind, NodeStatus, Timestamp, VaultOp};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedNode {
    pub node_id: NodeId,
    pub ops: Vec<VaultOp>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenamedNode {
    pub node_id: NodeId,
    pub old_name: String,
    pub new_name: String,
    pub ops: Vec<VaultOp>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovedNode {
    pub node_id: NodeId,
    pub old_parent_id: NodeId,
    pub new_parent_id: NodeId,
    pub ops: Vec<VaultOp>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletedSubtree {
    pub root_id: NodeId,
    pub deleted: Vec<NodeId>,
    pub ops: Vec<VaultOp>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeSummary {
    pub node_id: NodeId,
    pub parent_id: Option<NodeId>,
    pub kind: NodeKind,
    pub name: String,
    pub status: NodeStatus,
    pub mime_type: Option<String>,
    pub size_bytes: Option<u64>,
    pub stored_size_bytes: Option<u64>,
    pub created_at: Timestamp,
    pub modified_at: Timestamp,
}

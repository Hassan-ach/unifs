use unifs_types::{NodeId, VaultOp};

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

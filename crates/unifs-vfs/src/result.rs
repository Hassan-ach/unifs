use unifs_types::{NodeId, VaultOp};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedNode {
    pub node_id: NodeId,
    pub ops: Vec<VaultOp>,
}

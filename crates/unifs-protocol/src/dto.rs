use std::fmt;

use serde::{Deserialize, Serialize};
use unifs_types::{
    AccountId, AccountRole, AccountStatus, EncryptionMode, NodeId, NodeKind, NodeStatus, ProviderId,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeSummary {
    pub node_id: NodeId,
    pub parent_id: Option<NodeId>,
    pub kind: NodeKind,
    pub name: String,
    pub size_bytes: Option<u64>,
    pub stored_size_bytes: Option<u64>,
    pub encryption_mode: Option<EncryptionMode>,
    pub status: NodeStatus,
    pub part_count: u32,
    pub has_thumbnail: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct AccountSummary {
    pub account_id: AccountId,
    pub provider: ProviderId,
    pub display_identifier: String,
    pub status: AccountStatus,
    pub role: AccountRole,
    pub total_capacity_bytes: Option<u64>,
    pub used_capacity_bytes: Option<u64>,
}

impl fmt::Debug for AccountSummary {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AccountSummary")
            .field("account_id", &self.account_id)
            .field("provider", &self.provider)
            .field("display_identifier", &"[redacted]")
            .field("status", &self.status)
            .field("role", &self.role)
            .field("total_capacity_bytes", &self.total_capacity_bytes)
            .field("used_capacity_bytes", &self.used_capacity_bytes)
            .finish()
    }
}

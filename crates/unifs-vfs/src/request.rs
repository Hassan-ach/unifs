use unifs_types::{
    AppHash, EncryptionMode, KeyVersion, MediaMetadata, NodeId, NodeKind, NodeStatus, ProviderHash,
    Timestamp,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewFolder {
    pub node_id: NodeId,
    pub parent_id: NodeId,
    pub name: String,
    pub created_at: Timestamp,
    pub modified_at: Timestamp,
    pub encryption_mode: EncryptionMode,
    pub key_version: KeyVersion,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenameRequest {
    pub node_id: NodeId,
    pub new_name: String,
    pub modified_at: Timestamp,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchQuery {
    pub name_contains: Option<String>,
    pub kind: Option<NodeKind>,
    pub mime_type: Option<String>,
    pub status: Option<NodeStatus>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveRequest {
    pub node_id: NodeId,
    pub new_parent_id: NodeId,
    pub modified_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewFile {
    pub node_id: NodeId,
    pub parent_id: NodeId,
    pub name: String,
    pub created_at: Timestamp,
    pub modified_at: Timestamp,
    pub mime_type: String,
    pub size_bytes: Option<u64>,
    pub stored_size_bytes: Option<u64>,
    pub encryption_mode: EncryptionMode,
    pub key_version: KeyVersion,
    pub provider_hash: Option<ProviderHash>,
    pub app_hash: Option<AppHash>,
    pub status: NodeStatus,
    pub media_metadata: Option<MediaMetadata>,
}

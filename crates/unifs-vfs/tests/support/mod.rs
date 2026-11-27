#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, dead_code)]

use unifs_types::{
    EncryptionMode, KeyVersion, NodeId, NodeKind, NodeRecord, NodeStatus, Timestamp,
};

pub fn id(value: u128) -> NodeId {
    NodeId::parse_str(&uuid_text(value)).unwrap()
}

pub fn ts(unix_ms: i64) -> Timestamp {
    Timestamp { unix_ms }
}

pub fn folder(node_id: NodeId, parent_id: Option<NodeId>, name: &str) -> NodeRecord {
    NodeRecord {
        node_id,
        parent_id,
        kind: NodeKind::Folder,
        name: name.to_owned(),
        created_at: ts(1_000),
        modified_at: ts(1_000),
        mime_type: None,
        size_bytes: None,
        stored_size_bytes: None,
        encryption_mode: EncryptionMode::Plain,
        key_version: KeyVersion(1),
        provider_hash: None,
        app_hash: None,
        status: NodeStatus::Complete,
        media_metadata: None,
        inline_thumbnail: None,
    }
}

pub fn file(node_id: NodeId, parent_id: Option<NodeId>, name: &str) -> NodeRecord {
    NodeRecord {
        kind: NodeKind::File,
        mime_type: Some("text/plain".to_owned()),
        size_bytes: Some(4),
        stored_size_bytes: Some(4),
        ..folder(node_id, parent_id, name)
    }
}

pub fn root() -> NodeRecord {
    folder(id(1), None, "root")
}

fn uuid_text(value: u128) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        (value >> 96) as u32,
        (value >> 80) as u16,
        (value >> 64) as u16,
        (value >> 48) as u16,
        value & 0xffff_ffff_ffff
    )
}

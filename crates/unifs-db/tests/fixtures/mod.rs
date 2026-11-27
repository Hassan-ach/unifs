#![allow(dead_code)]

use std::fmt::Write as _;

use unifs_types::{AccountId, DeviceId, NodeId, RequestId, StorageConfig, Timestamp, VaultId};

pub const T0: Timestamp = Timestamp { unix_ms: 1_700_000_000_000 };
pub const T1: Timestamp = Timestamp { unix_ms: 1_700_000_001_000 };
pub const T2: Timestamp = Timestamp { unix_ms: 1_700_000_002_000 };

pub fn uuid_text(value: u128) -> String {
    let bytes = value.to_be_bytes();
    let mut out = String::with_capacity(36);
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        write!(out, "{byte:02x}").unwrap();
    }
    out
}

pub fn request(value: u128) -> RequestId {
    RequestId::parse_str(&uuid_text(value)).unwrap()
}

pub fn vault_id(value: u128) -> VaultId {
    VaultId::parse_str(&uuid_text(value)).unwrap()
}

pub fn device_id(value: u128) -> DeviceId {
    DeviceId::parse_str(&uuid_text(value)).unwrap()
}

pub fn account_id(value: u128) -> AccountId {
    AccountId::parse_str(&uuid_text(value)).unwrap()
}

pub fn node_id(value: u128) -> NodeId {
    NodeId::parse_str(&uuid_text(value)).unwrap()
}

pub fn plain_storage_config() -> StorageConfig {
    StorageConfig::new_vault_default(unifs_types::EncryptionMode::Plain)
}

pub fn account_record(
    value: u128,
    role: unifs_types::AccountRole,
    status: unifs_types::AccountStatus,
    display: &str,
) -> unifs_types::AccountRecord {
    unifs_types::AccountRecord {
        account_id: account_id(value),
        provider: unifs_types::ProviderId::Gdrive,
        display_identifier: display.to_owned(),
        status,
        role,
        total_capacity_bytes: Some(1_000_000_000),
        used_capacity_bytes: Some(0),
        provider_references: std::collections::HashMap::new(),
    }
}

pub fn folder_node(value: u128, parent: Option<NodeId>, name: &str) -> unifs_types::NodeRecord {
    unifs_types::NodeRecord {
        node_id: node_id(value),
        parent_id: parent,
        kind: unifs_types::NodeKind::Folder,
        name: name.to_owned(),
        created_at: T0,
        modified_at: T0,
        mime_type: None,
        size_bytes: None,
        stored_size_bytes: None,
        encryption_mode: unifs_types::EncryptionMode::Plain,
        key_version: unifs_types::KeyVersion(1),
        provider_hash: None,
        app_hash: None,
        status: unifs_types::NodeStatus::Complete,
        media_metadata: None,
        inline_thumbnail: None,
    }
}

pub fn file_node(
    value: u128,
    parent: Option<NodeId>,
    name: &str,
    stored_size: u64,
) -> unifs_types::NodeRecord {
    unifs_types::NodeRecord {
        node_id: node_id(value),
        parent_id: parent,
        kind: unifs_types::NodeKind::File,
        name: name.to_owned(),
        created_at: T0,
        modified_at: T0,
        mime_type: Some("text/plain".to_owned()),
        size_bytes: Some(stored_size),
        stored_size_bytes: Some(stored_size),
        encryption_mode: unifs_types::EncryptionMode::Plain,
        key_version: unifs_types::KeyVersion(1),
        provider_hash: None,
        app_hash: None,
        status: unifs_types::NodeStatus::Complete,
        media_metadata: None,
        inline_thumbnail: None,
    }
}

pub fn part_record(
    file: NodeId,
    index: u32,
    offset: u64,
    length: u64,
    account: AccountId,
) -> unifs_types::PartRecord {
    unifs_types::PartRecord {
        file_id: file,
        part_index: unifs_types::PartIndex(index),
        byte_offset: offset,
        byte_length: length,
        account_id: account,
        provider_object_id: unifs_types::ProviderObjectId::new(format!("object-{index}")).unwrap(),
        cloud_object_name: unifs_types::CloudObjectName::parse_hex(&format!("{index:032x}"))
            .unwrap(),
        provider_hash: None,
        app_hash: None,
        provider_modified_at: unifs_types::ProviderTimestamp::from_provider_string(
            "2023-11-14T22:13:20Z".to_owned(),
        ),
        status: unifs_types::PartStatus::Complete,
    }
}

pub fn snapshot_payload(
    vault: VaultId,
    revision: u64,
    accounts: Vec<unifs_types::AccountRecord>,
    nodes: Vec<unifs_types::NodeRecord>,
    parts: Vec<unifs_types::PartRecord>,
) -> unifs_types::SnapshotPayload {
    unifs_types::SnapshotPayload {
        vault_id: vault,
        format_version: unifs_types::VaultFormatVersion(1),
        revision: unifs_types::VaultRevision(revision),
        vault_key_version: unifs_types::KeyVersion(1),
        created_at: T0,
        accounts,
        nodes,
        parts,
        storage_config: plain_storage_config(),
        pending_ops: Vec::new(),
    }
}

pub fn change_record(
    vault: VaultId,
    revision: u64,
    base_revision: u64,
    device: DeviceId,
    operations: Vec<unifs_types::VaultOp>,
) -> unifs_types::ChangeRecordHeader {
    unifs_types::ChangeRecordHeader {
        vault_id: vault,
        revision: unifs_types::VaultRevision(revision),
        base_revision: unifs_types::VaultRevision(base_revision),
        device_id: device,
        created_at: T1,
        operations,
    }
}

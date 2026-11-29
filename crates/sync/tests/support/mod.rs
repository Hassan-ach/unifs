#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use provider_api::ObjectInfo;
use types::{ProviderTimestamp, Timestamp, VaultRevision};

pub fn change_name(revision: u64, suffix: &str) -> String {
    format!("change-{revision:020}-{suffix}")
}

pub fn envelope_name(revision: u64) -> String {
    format!("envelope-{revision:020}")
}

pub fn object(name: &str, created_ms: i64, id: &str) -> ObjectInfo {
    ObjectInfo {
        provider_object_id: id.as_bytes().to_vec(),
        name: name.as_bytes().to_vec(),
        size: 1,
        created_at: ProviderTimestamp {
            original_string: created_ms.to_string(),
            parsed_unix_ms: Some(created_ms),
        },
        modified_at: ProviderTimestamp {
            original_string: created_ms.to_string(),
            parsed_unix_ms: Some(created_ms),
        },
        checksum: None,
    }
}

pub fn change_object(revision: u64, suffix: &str, created_ms: i64, id: &str) -> ObjectInfo {
    object(&change_name(revision, suffix), created_ms, id)
}

pub fn envelope_object(revision: u64, created_ms: i64, id: &str) -> ObjectInfo {
    object(&envelope_name(revision), created_ms, id)
}

pub fn revision(value: u64) -> VaultRevision {
    VaultRevision(value)
}

pub fn timestamp(unix_ms: i64) -> Timestamp {
    Timestamp { unix_ms }
}

pub fn uid(value: u128) -> String {
    format!("00000000-0000-0000-0000-{value:012x}")
}

pub fn vault_id() -> types::VaultId {
    types::VaultId::parse_str(&uid(1)).unwrap()
}

pub fn device(value: u128) -> types::DeviceId {
    types::DeviceId::parse_str(&uid(value)).unwrap()
}

pub fn node_id(value: u128) -> types::NodeId {
    types::NodeId::parse_str(&uid(value)).unwrap()
}

pub fn account_id(value: u128) -> types::AccountId {
    types::AccountId::parse_str(&uid(value)).unwrap()
}

pub fn master_account() -> types::AccountRecord {
    use std::collections::HashMap;
    types::AccountRecord {
        account_id: account_id(10),
        provider: types::ProviderId::Gdrive,
        display_identifier: "master@example.test".to_owned(),
        status: types::AccountStatus::Active,
        role: types::AccountRole::Master,
        total_capacity_bytes: Some(1_000_000),
        used_capacity_bytes: Some(1_000),
        provider_references: HashMap::new(),
    }
}

pub fn folder(id: u128, parent: Option<u128>, name: &str) -> types::NodeRecord {
    node(id, parent, name, types::NodeKind::Folder)
}

pub fn file(id: u128, parent: Option<u128>, name: &str) -> types::NodeRecord {
    node(id, parent, name, types::NodeKind::File)
}

fn node(id: u128, parent: Option<u128>, name: &str, kind: types::NodeKind) -> types::NodeRecord {
    let now = timestamp(1_700_000_000_000);
    let (mime_type, size_bytes, stored_size_bytes) = match kind {
        types::NodeKind::File => (Some("application/octet-stream".to_owned()), Some(1), Some(1)),
        types::NodeKind::Folder => (None, None, None),
    };
    types::NodeRecord {
        node_id: node_id(id),
        parent_id: parent.map(node_id),
        kind,
        name: name.to_owned(),
        created_at: now,
        modified_at: now,
        mime_type,
        size_bytes,
        stored_size_bytes,
        encryption_mode: types::EncryptionMode::Encrypted,
        key_version: types::KeyVersion(1),
        provider_hash: None,
        app_hash: None,
        status: types::NodeStatus::Complete,
        media_metadata: None,
        inline_thumbnail: None,
    }
}

pub fn state(nodes: Vec<types::NodeRecord>) -> vault::VaultState {
    state_at(5, nodes)
}

pub fn state_at(revision_value: u64, nodes: Vec<types::NodeRecord>) -> vault::VaultState {
    let payload = types::SnapshotPayload {
        vault_id: vault_id(),
        format_version: types::VaultFormatVersion(1),
        revision: revision(revision_value),
        vault_key_version: types::KeyVersion(1),
        created_at: timestamp(1_700_000_000_000),
        accounts: vec![master_account()],
        nodes,
        parts: Vec::new(),
        storage_config: types::StorageConfig::new_vault_default(types::EncryptionMode::Encrypted),
        pending_ops: Vec::new(),
    };
    vault::VaultState::from_snapshot(payload).unwrap()
}

pub fn winner(operations: Vec<types::VaultOp>) -> types::ChangeRecordHeader {
    types::ChangeRecordHeader {
        vault_id: vault_id(),
        revision: revision(6),
        base_revision: revision(5),
        device_id: device(200),
        created_at: timestamp(1_700_000_000_100),
        operations,
    }
}

pub fn create_folder(id: u128, parent: u128, name: &str) -> types::VaultOp {
    types::VaultOp::NodeCreated { record: folder(id, Some(parent), name) }
}

pub fn create_file(id: u128, parent: u128, name: &str) -> types::VaultOp {
    types::VaultOp::NodeCreated { record: file(id, Some(parent), name) }
}

pub fn create_root_folder(id: u128, name: &str) -> types::VaultOp {
    types::VaultOp::NodeCreated { record: folder(id, None, name) }
}

pub fn update_name(id: u128, name: &str) -> types::VaultOp {
    types::VaultOp::NodeUpdated {
        node_id: node_id(id),
        patch: types::NodeRecordPatch { name: Some(name.to_owned()), ..Default::default() },
    }
}

pub fn move_node(id: u128, parent: u128) -> types::VaultOp {
    types::VaultOp::NodeMoved { node_id: node_id(id), new_parent_id: node_id(parent) }
}

pub fn delete_node(id: u128) -> types::VaultOp {
    types::VaultOp::NodeDeleted { node_id: node_id(id) }
}

pub fn record_name(value: u64, suffix: [u8; 4]) -> vault::ChangeRecordName {
    vault::ChangeRecordName::from_suffix(revision(value), suffix)
}

pub fn pending_op(
    id: u128,
    kind: types::PendingVaultOpKind,
    started_by: u128,
) -> types::PendingVaultOpSummary {
    types::PendingVaultOpSummary {
        op_id: types::VaultId::parse_str(&uid(id)).unwrap().as_uuid(),
        kind,
        started_by_device: device(started_by),
        started_at: timestamp(1_700_000_000_000),
        subject_account_id: None,
        note: None,
    }
}

pub fn state_with_pending(
    nodes: Vec<types::NodeRecord>,
    pending_ops: Vec<types::PendingVaultOpSummary>,
) -> vault::VaultState {
    let payload = types::SnapshotPayload {
        vault_id: vault_id(),
        format_version: types::VaultFormatVersion(1),
        revision: revision(5),
        vault_key_version: types::KeyVersion(1),
        created_at: timestamp(1_700_000_000_000),
        accounts: vec![master_account()],
        nodes,
        parts: Vec::new(),
        storage_config: types::StorageConfig::new_vault_default(types::EncryptionMode::Encrypted),
        pending_ops,
    };
    vault::VaultState::from_snapshot(payload).unwrap()
}

pub fn part(file: u128, account: u128) -> types::PartRecord {
    types::PartRecord {
        file_id: node_id(file),
        part_index: types::PartIndex(0),
        byte_offset: 0,
        byte_length: 1,
        account_id: account_id(account),
        provider_object_id: types::ProviderObjectId::parse_bytes(b"part-object").unwrap(),
        cloud_object_name: types::CloudObjectName::parse_hex("00000000000000000000000000000001")
            .unwrap(),
        provider_hash: None,
        app_hash: None,
        provider_modified_at: types::ProviderTimestamp {
            original_string: "1700000000000".to_owned(),
            parsed_unix_ms: Some(1_700_000_000_000),
        },
        status: types::PartStatus::Complete,
    }
}

pub fn state_with_parts(
    nodes: Vec<types::NodeRecord>,
    parts: Vec<types::PartRecord>,
) -> vault::VaultState {
    let payload = types::SnapshotPayload {
        vault_id: vault_id(),
        format_version: types::VaultFormatVersion(1),
        revision: revision(5),
        vault_key_version: types::KeyVersion(1),
        created_at: timestamp(1_700_000_000_000),
        accounts: vec![master_account()],
        nodes,
        parts,
        storage_config: types::StorageConfig::new_vault_default(types::EncryptionMode::Encrypted),
        pending_ops: Vec::new(),
    };
    vault::VaultState::from_snapshot(payload).unwrap()
}

#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use unifs_provider_api::ObjectInfo;
use unifs_types::{ProviderTimestamp, Timestamp, VaultRevision};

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

pub fn vault_id() -> unifs_types::VaultId {
    unifs_types::VaultId::parse_str(&uid(1)).unwrap()
}

pub fn device(value: u128) -> unifs_types::DeviceId {
    unifs_types::DeviceId::parse_str(&uid(value)).unwrap()
}

pub fn node_id(value: u128) -> unifs_types::NodeId {
    unifs_types::NodeId::parse_str(&uid(value)).unwrap()
}

pub fn account_id(value: u128) -> unifs_types::AccountId {
    unifs_types::AccountId::parse_str(&uid(value)).unwrap()
}

pub fn master_account() -> unifs_types::AccountRecord {
    use std::collections::HashMap;
    unifs_types::AccountRecord {
        account_id: account_id(10),
        provider: unifs_types::ProviderId::Gdrive,
        display_identifier: "master@example.test".to_owned(),
        status: unifs_types::AccountStatus::Active,
        role: unifs_types::AccountRole::Master,
        total_capacity_bytes: Some(1_000_000),
        used_capacity_bytes: Some(1_000),
        provider_references: HashMap::new(),
    }
}

pub fn folder(id: u128, parent: Option<u128>, name: &str) -> unifs_types::NodeRecord {
    node(id, parent, name, unifs_types::NodeKind::Folder)
}

pub fn file(id: u128, parent: Option<u128>, name: &str) -> unifs_types::NodeRecord {
    node(id, parent, name, unifs_types::NodeKind::File)
}

fn node(
    id: u128,
    parent: Option<u128>,
    name: &str,
    kind: unifs_types::NodeKind,
) -> unifs_types::NodeRecord {
    let now = timestamp(1_700_000_000_000);
    let (mime_type, size_bytes, stored_size_bytes) = match kind {
        unifs_types::NodeKind::File => {
            (Some("application/octet-stream".to_owned()), Some(1), Some(1))
        }
        unifs_types::NodeKind::Folder => (None, None, None),
    };
    unifs_types::NodeRecord {
        node_id: node_id(id),
        parent_id: parent.map(node_id),
        kind,
        name: name.to_owned(),
        created_at: now,
        modified_at: now,
        mime_type,
        size_bytes,
        stored_size_bytes,
        encryption_mode: unifs_types::EncryptionMode::Encrypted,
        key_version: unifs_types::KeyVersion(1),
        provider_hash: None,
        app_hash: None,
        status: unifs_types::NodeStatus::Complete,
        media_metadata: None,
        inline_thumbnail: None,
    }
}

pub fn state(nodes: Vec<unifs_types::NodeRecord>) -> unifs_vault::VaultState {
    state_at(5, nodes)
}

pub fn state_at(
    revision_value: u64,
    nodes: Vec<unifs_types::NodeRecord>,
) -> unifs_vault::VaultState {
    let payload = unifs_types::SnapshotPayload {
        vault_id: vault_id(),
        format_version: unifs_types::VaultFormatVersion(1),
        revision: revision(revision_value),
        vault_key_version: unifs_types::KeyVersion(1),
        created_at: timestamp(1_700_000_000_000),
        accounts: vec![master_account()],
        nodes,
        parts: Vec::new(),
        storage_config: unifs_types::StorageConfig::new_vault_default(
            unifs_types::EncryptionMode::Encrypted,
        ),
        pending_ops: Vec::new(),
    };
    unifs_vault::VaultState::from_snapshot(payload).unwrap()
}

pub fn winner(operations: Vec<unifs_types::VaultOp>) -> unifs_types::ChangeRecordHeader {
    unifs_types::ChangeRecordHeader {
        vault_id: vault_id(),
        revision: revision(6),
        base_revision: revision(5),
        device_id: device(200),
        created_at: timestamp(1_700_000_000_100),
        operations,
    }
}

pub fn create_folder(id: u128, parent: u128, name: &str) -> unifs_types::VaultOp {
    unifs_types::VaultOp::NodeCreated { record: folder(id, Some(parent), name) }
}

pub fn create_file(id: u128, parent: u128, name: &str) -> unifs_types::VaultOp {
    unifs_types::VaultOp::NodeCreated { record: file(id, Some(parent), name) }
}

pub fn create_root_folder(id: u128, name: &str) -> unifs_types::VaultOp {
    unifs_types::VaultOp::NodeCreated { record: folder(id, None, name) }
}

pub fn update_name(id: u128, name: &str) -> unifs_types::VaultOp {
    unifs_types::VaultOp::NodeUpdated {
        node_id: node_id(id),
        patch: unifs_types::NodeRecordPatch { name: Some(name.to_owned()), ..Default::default() },
    }
}

pub fn move_node(id: u128, parent: u128) -> unifs_types::VaultOp {
    unifs_types::VaultOp::NodeMoved { node_id: node_id(id), new_parent_id: node_id(parent) }
}

pub fn delete_node(id: u128) -> unifs_types::VaultOp {
    unifs_types::VaultOp::NodeDeleted { node_id: node_id(id) }
}

pub fn record_name(value: u64, suffix: [u8; 4]) -> unifs_vault::ChangeRecordName {
    unifs_vault::ChangeRecordName::from_suffix(revision(value), suffix)
}

pub fn pending_op(
    id: u128,
    kind: unifs_types::PendingVaultOpKind,
    started_by: u128,
) -> unifs_types::PendingVaultOpSummary {
    unifs_types::PendingVaultOpSummary {
        op_id: unifs_types::VaultId::parse_str(&uid(id)).unwrap().as_uuid(),
        kind,
        started_by_device: device(started_by),
        started_at: timestamp(1_700_000_000_000),
        subject_account_id: None,
        note: None,
    }
}

pub fn state_with_pending(
    nodes: Vec<unifs_types::NodeRecord>,
    pending_ops: Vec<unifs_types::PendingVaultOpSummary>,
) -> unifs_vault::VaultState {
    let payload = unifs_types::SnapshotPayload {
        vault_id: vault_id(),
        format_version: unifs_types::VaultFormatVersion(1),
        revision: revision(5),
        vault_key_version: unifs_types::KeyVersion(1),
        created_at: timestamp(1_700_000_000_000),
        accounts: vec![master_account()],
        nodes,
        parts: Vec::new(),
        storage_config: unifs_types::StorageConfig::new_vault_default(
            unifs_types::EncryptionMode::Encrypted,
        ),
        pending_ops,
    };
    unifs_vault::VaultState::from_snapshot(payload).unwrap()
}

pub fn part(file: u128, account: u128) -> unifs_types::PartRecord {
    unifs_types::PartRecord {
        file_id: node_id(file),
        part_index: unifs_types::PartIndex(0),
        byte_offset: 0,
        byte_length: 1,
        account_id: account_id(account),
        provider_object_id: unifs_types::ProviderObjectId::parse_bytes(b"part-object").unwrap(),
        cloud_object_name: unifs_types::CloudObjectName::parse_hex(
            "00000000000000000000000000000001",
        )
        .unwrap(),
        provider_hash: None,
        app_hash: None,
        provider_modified_at: unifs_types::ProviderTimestamp {
            original_string: "1700000000000".to_owned(),
            parsed_unix_ms: Some(1_700_000_000_000),
        },
        status: unifs_types::PartStatus::Complete,
    }
}

pub fn state_with_parts(
    nodes: Vec<unifs_types::NodeRecord>,
    parts: Vec<unifs_types::PartRecord>,
) -> unifs_vault::VaultState {
    let payload = unifs_types::SnapshotPayload {
        vault_id: vault_id(),
        format_version: unifs_types::VaultFormatVersion(1),
        revision: revision(5),
        vault_key_version: unifs_types::KeyVersion(1),
        created_at: timestamp(1_700_000_000_000),
        accounts: vec![master_account()],
        nodes,
        parts,
        storage_config: unifs_types::StorageConfig::new_vault_default(
            unifs_types::EncryptionMode::Encrypted,
        ),
        pending_ops: Vec::new(),
    };
    unifs_vault::VaultState::from_snapshot(payload).unwrap()
}

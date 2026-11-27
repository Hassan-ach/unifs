#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use uuid::Uuid;

use unifs_types::{
    AccountId, AccountRecord, AccountRole, AccountStatus, AppHash, ChangeRecordHeader,
    CloudObjectName, DeviceId, EncryptionMode, FileId, KeyVersion, MediaMetadata, NodeId, NodeKind,
    NodeRecord, NodeStatus, PartIndex, PartRecord, PartStatus, PendingVaultOpKind,
    PendingVaultOpSummary, ProviderChecksumAlg, ProviderHash, ProviderId, ProviderObjectId,
    ProviderTimestamp, SnapshotPayload, StorageConfig, Timestamp, VaultFormatVersion, VaultId,
    VaultOp, VaultRevision,
};

pub const NOW_MS: i64 = 1_700_000_000_000;

pub fn timestamp(unix_ms: i64) -> Timestamp {
    Timestamp { unix_ms }
}

pub fn now() -> Timestamp {
    timestamp(NOW_MS)
}

pub fn vault_id() -> VaultId {
    VaultId::from_uuid(Uuid::from_u128(1))
}

pub fn master_account_id() -> AccountId {
    AccountId::from_uuid(Uuid::from_u128(10))
}

pub fn secondary_account_id() -> AccountId {
    AccountId::from_uuid(Uuid::from_u128(11))
}

pub fn backup_account_id() -> AccountId {
    AccountId::from_uuid(Uuid::from_u128(12))
}

pub fn root_id() -> NodeId {
    NodeId::from_uuid(Uuid::from_u128(100))
}

pub fn file_id() -> NodeId {
    NodeId::from_uuid(Uuid::from_u128(101))
}

pub fn deleting_file_id() -> NodeId {
    NodeId::from_uuid(Uuid::from_u128(102))
}

pub fn folder_id() -> NodeId {
    NodeId::from_uuid(Uuid::from_u128(103))
}

pub fn device_id() -> DeviceId {
    DeviceId::from_uuid(Uuid::from_u128(200))
}

pub fn pending_op_id() -> Uuid {
    Uuid::from_u128(300)
}

fn references(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect()
}

pub fn master_account() -> AccountRecord {
    AccountRecord {
        account_id: master_account_id(),
        provider: ProviderId::Gdrive,
        display_identifier: "master@example.test".into(),
        status: AccountStatus::Active,
        role: AccountRole::Master,
        total_capacity_bytes: Some(15_000_000_000),
        used_capacity_bytes: Some(1_000),
        provider_references: references(&[("folder", "master-folder"), ("shared", "shared-id")]),
    }
}

pub fn secondary_account() -> AccountRecord {
    AccountRecord {
        account_id: secondary_account_id(),
        provider: ProviderId::Gdrive,
        display_identifier: "secondary@example.test".into(),
        status: AccountStatus::Active,
        role: AccountRole::Secondary,
        total_capacity_bytes: Some(15_000_000_000),
        used_capacity_bytes: Some(500),
        provider_references: references(&[("folder", "secondary-folder")]),
    }
}

pub fn backup_account() -> AccountRecord {
    AccountRecord {
        account_id: backup_account_id(),
        provider: ProviderId::Gdrive,
        display_identifier: "backup@example.test".into(),
        status: AccountStatus::Disconnected,
        role: AccountRole::Backup,
        total_capacity_bytes: None,
        used_capacity_bytes: None,
        provider_references: HashMap::new(),
    }
}

pub fn folder(parent: Option<NodeId>, id: NodeId, name: &str) -> NodeRecord {
    NodeRecord {
        node_id: id,
        parent_id: parent,
        kind: NodeKind::Folder,
        name: name.into(),
        created_at: now(),
        modified_at: now(),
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

pub fn file(parent: NodeId, id: NodeId, name: &str, status: NodeStatus) -> NodeRecord {
    NodeRecord {
        node_id: id,
        parent_id: Some(parent),
        kind: NodeKind::File,
        name: name.into(),
        created_at: now(),
        modified_at: now(),
        mime_type: Some("application/octet-stream".into()),
        size_bytes: Some(26),
        stored_size_bytes: Some(42),
        encryption_mode: EncryptionMode::Encrypted,
        key_version: KeyVersion(2),
        provider_hash: Some(ProviderHash {
            algorithm: ProviderChecksumAlg::Md5,
            digest: vec![0xab; 16],
        }),
        app_hash: Some(AppHash { digest: vec![0xcd; 32] }),
        status,
        media_metadata: Some(MediaMetadata {
            width_pixels: Some(640),
            height_pixels: Some(480),
            duration_ms: None,
        }),
        inline_thumbnail: None,
    }
}

pub fn text_file(parent: NodeId, id: NodeId, name: &str, status: NodeStatus) -> NodeRecord {
    NodeRecord {
        node_id: id,
        parent_id: Some(parent),
        kind: NodeKind::File,
        name: name.into(),
        created_at: now(),
        modified_at: now(),
        mime_type: Some("text/plain".into()),
        size_bytes: Some(4),
        stored_size_bytes: Some(20),
        encryption_mode: EncryptionMode::Plain,
        key_version: KeyVersion(1),
        provider_hash: None,
        app_hash: None,
        status,
        media_metadata: None,
        inline_thumbnail: None,
    }
}

pub fn part(file_id: NodeId, index: u32, account_id: AccountId, length: u64) -> PartRecord {
    PartRecord {
        file_id,
        part_index: PartIndex(index),
        byte_offset: u64::from(index) * length,
        byte_length: length,
        account_id,
        provider_object_id: ProviderObjectId::new(format!("drive-object-{index}"))
            .expect("provider object id"),
        cloud_object_name: CloudObjectName::parse_hex(&format!("{index:032x}"))
            .expect("cloud object name"),
        provider_hash: Some(ProviderHash {
            algorithm: ProviderChecksumAlg::Md5,
            digest: vec![0x11; 16],
        }),
        app_hash: Some(AppHash { digest: vec![0x22; 32] }),
        provider_modified_at: ProviderTimestamp::from_provider_string(
            "2020-01-01T00:00:00Z".into(),
        ),
        status: PartStatus::Complete,
    }
}

pub fn base_snapshot() -> SnapshotPayload {
    SnapshotPayload {
        vault_id: vault_id(),
        format_version: VaultFormatVersion(1),
        revision: VaultRevision(1),
        vault_key_version: KeyVersion(1),
        created_at: now(),
        accounts: vec![master_account(), secondary_account(), backup_account()],
        nodes: vec![
            folder(None, root_id(), "root"),
            folder(Some(root_id()), folder_id(), "docs"),
            file(root_id(), file_id(), "flagged.bin", NodeStatus::Flagged),
            text_file(folder_id(), deleting_file_id(), "gone.txt", NodeStatus::Deleting),
        ],
        parts: vec![part(file_id(), 0, secondary_account_id(), 42)],
        storage_config: StorageConfig::new_vault_default(EncryptionMode::Plain),
        pending_ops: vec![PendingVaultOpSummary {
            op_id: pending_op_id(),
            kind: PendingVaultOpKind::Migration,
            started_by_device: device_id(),
            started_at: now(),
            subject_account_id: Some(secondary_account_id()),
            note: Some("move parts".into()),
        }],
    }
}

pub fn base_change_record() -> ChangeRecordHeader {
    let new_folder = folder(Some(root_id()), NodeId::from_uuid(Uuid::from_u128(104)), "media");
    ChangeRecordHeader {
        vault_id: vault_id(),
        revision: VaultRevision(2),
        base_revision: VaultRevision(1),
        device_id: device_id(),
        created_at: now(),
        operations: vec![
            VaultOp::NodeCreated { record: new_folder },
            VaultOp::ThumbnailSet { node_id: file_id(), inline_thumbnail: Some(vec![1, 2, 3]) },
            VaultOp::ConfigChanged {
                patch: unifs_types::StorageConfigPatch {
                    encryption_default: Some(EncryptionMode::Encrypted),
                    ..Default::default()
                },
            },
        ],
    }
}

pub fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

pub fn read_hex(name: &str) -> String {
    fs::read_to_string(fixture_path(name))
        .unwrap_or_else(|_| panic!("missing fixture {name}"))
        .trim()
        .to_owned()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn assert_golden(name: &str, bytes: &[u8]) {
    let actual = hex(bytes);
    let path = fixture_path(name);
    if std::env::var("UPDATE_GOLDEN").as_deref() == Ok("1") {
        fs::write(&path, format!("{actual}\n")).expect("write golden");
        return;
    }
    let expected = fs::read_to_string(&path).unwrap_or_else(|_| panic!("missing {name}"));
    assert_eq!(actual, expected.trim(), "golden mismatch for {name}");
}

pub fn find_key<'a>(value: &'a ciborium::Value, key: &str) -> Option<&'a ciborium::Value> {
    value
        .as_map()?
        .iter()
        .find(|(candidate, _)| candidate.as_text() == Some(key))
        .map(|(_, child)| child)
}

pub fn reverse_maps(value: &mut ciborium::Value) {
    match value {
        ciborium::Value::Array(items) => {
            for item in items.iter_mut() {
                reverse_maps(item);
            }
        }
        ciborium::Value::Map(entries) => {
            for (key, child) in entries.iter_mut() {
                reverse_maps(key);
                reverse_maps(child);
            }
            entries.reverse();
        }
        ciborium::Value::Tag(_, child) => reverse_maps(child),
        _ => {}
    }
}

pub fn insert_top_level(bytes: &[u8], key: &str, value: ciborium::Value) -> Vec<u8> {
    let mut tree: ciborium::Value = ciborium::de::from_reader(bytes).expect("cbor value");
    if let ciborium::Value::Map(entries) = &mut tree {
        entries.push((ciborium::Value::Text(key.into()), value));
    }
    let mut out = Vec::new();
    ciborium::ser::into_writer(&tree, &mut out).expect("encode value");
    out
}

pub fn encode_value(value: &ciborium::Value) -> Vec<u8> {
    let mut out = Vec::new();
    ciborium::ser::into_writer(value, &mut out).expect("encode value");
    out
}

pub fn decode_value(bytes: &[u8]) -> ciborium::Value {
    ciborium::de::from_reader(bytes).expect("decode value")
}

pub fn file_id_alias(id: NodeId) -> FileId {
    FileId::from_uuid(id.as_uuid())
}

pub fn record(revision: u64, base: u64, operations: Vec<VaultOp>) -> ChangeRecordHeader {
    ChangeRecordHeader {
        vault_id: vault_id(),
        revision: VaultRevision(revision),
        base_revision: VaultRevision(base),
        device_id: device_id(),
        created_at: now(),
        operations,
    }
}

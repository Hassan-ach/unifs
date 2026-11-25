//! Minimal snapshot fixture C and CBOR round-trip (specs/unifs-types.md §11 item 17).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;

use uuid::Uuid;

use unifs_types::{
    AccountId, AccountRecord, AccountRole, AccountStatus, CloudObjectName, EncryptionMode, FileId,
    KeyVersion, NodeId, NodeKind, NodeRecord, NodeStatus, PartIndex, PartRecord, PartStatus,
    ProviderId, ProviderObjectId, ProviderTimestamp, SnapshotPayload, StorageConfig, Timestamp,
    ValidateShape, VaultFormatVersion, VaultId, VaultRevision,
};

fn fixture_snapshot() -> SnapshotPayload {
    let vault_id = VaultId::from_uuid(Uuid::from_u128(1));
    let master = AccountId::from_uuid(Uuid::from_u128(10));
    let secondary = AccountId::from_uuid(Uuid::from_u128(11));
    let backup = AccountId::from_uuid(Uuid::from_u128(12));
    let root = NodeId::from_uuid(Uuid::from_u128(100));
    let flagged_file = NodeId::from_uuid(Uuid::from_u128(101));
    let deleting_file = NodeId::from_uuid(Uuid::from_u128(102));
    let subfolder = NodeId::from_uuid(Uuid::from_u128(103));

    let ts = Timestamp { unix_ms: 1_700_000_000_000 };

    SnapshotPayload {
        vault_id,
        format_version: VaultFormatVersion(1),
        revision: VaultRevision(1),
        vault_key_version: KeyVersion(1),
        created_at: ts,
        accounts: vec![
            AccountRecord {
                account_id: master,
                provider: ProviderId::Gdrive,
                display_identifier: "master@example.test".into(),
                status: AccountStatus::Active,
                role: AccountRole::Master,
                total_capacity_bytes: Some(15_000_000_000),
                used_capacity_bytes: Some(1_000),
                provider_references: HashMap::new(),
            },
            AccountRecord {
                account_id: secondary,
                provider: ProviderId::Gdrive,
                display_identifier: "secondary@example.test".into(),
                status: AccountStatus::Active,
                role: AccountRole::Secondary,
                total_capacity_bytes: None,
                used_capacity_bytes: None,
                provider_references: HashMap::new(),
            },
            AccountRecord {
                account_id: backup,
                provider: ProviderId::Gdrive,
                display_identifier: "backup@example.test".into(),
                status: AccountStatus::Disconnected,
                role: AccountRole::Backup,
                total_capacity_bytes: None,
                used_capacity_bytes: None,
                provider_references: HashMap::new(),
            },
        ],
        nodes: vec![
            NodeRecord {
                node_id: root,
                parent_id: None,
                kind: NodeKind::Folder,
                name: "root".into(),
                created_at: ts,
                modified_at: ts,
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
            },
            NodeRecord {
                node_id: subfolder,
                parent_id: Some(root),
                kind: NodeKind::Folder,
                name: "docs".into(),
                created_at: ts,
                modified_at: ts,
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
            },
            NodeRecord {
                node_id: flagged_file,
                parent_id: Some(root),
                kind: NodeKind::File,
                name: "flagged.bin".into(),
                created_at: ts,
                modified_at: ts,
                mime_type: Some("application/octet-stream".into()),
                size_bytes: Some(10),
                stored_size_bytes: Some(26),
                encryption_mode: EncryptionMode::Encrypted,
                key_version: KeyVersion(1),
                provider_hash: None,
                app_hash: None,
                status: NodeStatus::Flagged,
                media_metadata: None,
                inline_thumbnail: None,
            },
            NodeRecord {
                node_id: deleting_file,
                parent_id: Some(subfolder),
                kind: NodeKind::File,
                name: "gone.txt".into(),
                created_at: ts,
                modified_at: ts,
                mime_type: Some("text/plain".into()),
                size_bytes: Some(4),
                stored_size_bytes: Some(20),
                encryption_mode: EncryptionMode::Plain,
                key_version: KeyVersion(1),
                provider_hash: None,
                app_hash: None,
                status: NodeStatus::Deleting,
                media_metadata: None,
                inline_thumbnail: None,
            },
        ],
        parts: vec![PartRecord {
            file_id: FileId::from_uuid(flagged_file.as_uuid()),
            part_index: PartIndex(0),
            byte_offset: 0,
            byte_length: 26,
            account_id: secondary,
            provider_object_id: ProviderObjectId::new("drive-object-1".into()).unwrap(),
            cloud_object_name: CloudObjectName::parse_hex("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
                .unwrap(),
            provider_hash: None,
            app_hash: None,
            provider_modified_at: ProviderTimestamp::from_provider_string(
                "2020-01-01T00:00:00Z".into(),
            ),
            status: PartStatus::Complete,
        }],
        storage_config: StorageConfig::new_vault_default(EncryptionMode::Plain),
        pending_ops: vec![],
    }
}

#[test]
fn minimal_snapshot_validates_and_cbor_round_trips() {
    let snap = fixture_snapshot();
    snap.validate_shape().unwrap();
    let mut bytes = Vec::new();
    ciborium::ser::into_writer(&snap, &mut bytes).unwrap();
    let decoded: SnapshotPayload = ciborium::de::from_reader(bytes.as_slice()).unwrap();
    assert_eq!(snap, decoded);
}

#[test]
fn minimal_snapshot_golden_hex_matches_fixture() {
    let snap = fixture_snapshot();
    let mut bytes = Vec::new();
    ciborium::ser::into_writer(&snap, &mut bytes).unwrap();
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/minimal_snapshot.cbor.hex");
    if std::env::var("UPDATE_GOLDEN").as_deref() == Ok("1") {
        std::fs::write(&path, format!("{hex}\n")).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("missing {}; run UPDATE_GOLDEN=1 cargo test", path.display()));
    let expected = expected.trim();
    assert_eq!(hex, expected, "golden mismatch");
}

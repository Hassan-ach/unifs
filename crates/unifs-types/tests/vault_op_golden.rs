//! VaultOp CBOR round-trips by group (specs/unifs-types.md §11 items 13–16).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use uuid::Uuid;

use unifs_types::ProviderChecksumAlg;
use unifs_types::{
    AccountId, AccountRecord, AccountRecordPatch, AccountRole, AccountStatus, CloudObjectName,
    DeviceId, EncryptionMode, NodeId, NodeKind, NodeRecord, NodeRecordPatch, NodeStatus, PartIndex,
    PartRecord, PartStatus, PendingVaultOpKind, PendingVaultOpSummary, ProviderId,
    ProviderObjectId, ProviderTimestamp, RotationScope, StorageConfigPatch, Timestamp,
    ValidateShape, VaultOp,
};
use unifs_types::{AppHash, ProviderHash};

#[test]
fn vault_ops_accounts_cbor_round_trip() {
    let account_id = AccountId::from_uuid(Uuid::new_v4());
    let ops = [
        VaultOp::AccountAdded {
            record: AccountRecord {
                account_id,
                provider: ProviderId::Gdrive,
                display_identifier: "a@test".into(),
                status: AccountStatus::Active,
                role: AccountRole::Secondary,
                total_capacity_bytes: None,
                used_capacity_bytes: None,
                provider_references: Default::default(),
            },
        },
        VaultOp::AccountUpdated {
            account_id,
            patch: AccountRecordPatch {
                status: Some(AccountStatus::Disconnected),
                ..Default::default()
            },
        },
        VaultOp::AccountRemoved { account_id },
    ];
    for op in ops {
        op.validate_shape().unwrap();
        round_trip(&op);
    }
}

#[test]
fn vault_ops_nodes_cbor_round_trip() {
    let node_id = NodeId::from_uuid(Uuid::new_v4());
    let parent = NodeId::from_uuid(Uuid::new_v4());
    let ts = Timestamp { unix_ms: 1_700_000_000_000 };
    let record = NodeRecord {
        node_id,
        parent_id: Some(parent),
        kind: NodeKind::File,
        name: "f.txt".into(),
        created_at: ts,
        modified_at: ts,
        mime_type: Some("text/plain".into()),
        size_bytes: Some(1),
        stored_size_bytes: Some(1),
        encryption_mode: EncryptionMode::Plain,
        key_version: unifs_types::KeyVersion(1),
        provider_hash: None,
        app_hash: None,
        status: NodeStatus::Complete,
        media_metadata: None,
        inline_thumbnail: None,
    };
    let ops = [
        VaultOp::NodeCreated { record },
        VaultOp::NodeUpdated {
            node_id,
            patch: NodeRecordPatch { name: Some("g.txt".into()), ..Default::default() },
        },
        VaultOp::NodeMoved { node_id, new_parent_id: parent },
        VaultOp::NodeDeleted { node_id },
    ];
    for op in ops {
        op.validate_shape().unwrap();
        round_trip(&op);
    }
}

#[test]
fn vault_ops_parts_thumb_config_cbor() {
    let file_id = NodeId::from_uuid(Uuid::new_v4());
    let account_id = AccountId::from_uuid(Uuid::new_v4());
    let node_id = file_id;
    let part = PartRecord {
        file_id,
        part_index: PartIndex(0),
        byte_offset: 0,
        byte_length: 4,
        account_id,
        provider_object_id: ProviderObjectId::new("o".into()).unwrap(),
        cloud_object_name: CloudObjectName::parse_hex("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb").unwrap(),
        provider_hash: Some(ProviderHash {
            algorithm: ProviderChecksumAlg::Md5,
            digest: vec![0; 16],
        }),
        app_hash: Some(AppHash { digest: vec![1; 32] }),
        provider_modified_at: ProviderTimestamp::from_provider_string("t".into()),
        status: PartStatus::Verified,
    };
    let ops = [
        VaultOp::PartsSet { file_id, parts: vec![part] },
        VaultOp::ThumbnailSet { node_id, inline_thumbnail: Some(vec![0, 1, 2]) },
        VaultOp::ConfigChanged {
            patch: StorageConfigPatch {
                encryption_default: Some(EncryptionMode::Encrypted),
                ..Default::default()
            },
        },
    ];
    for op in ops {
        op.validate_shape().unwrap();
        round_trip(&op);
    }
}

#[test]
fn vault_ops_pending_rotation_cbor() {
    let op_id = Uuid::new_v4();
    let device = DeviceId::from_uuid(Uuid::new_v4());
    let ts = Timestamp { unix_ms: 1_700_000_000_000 };
    let ops = [
        VaultOp::PendingOpSet {
            summary: PendingVaultOpSummary {
                op_id,
                kind: PendingVaultOpKind::VaultKeyRotation,
                started_by_device: device,
                started_at: ts,
                subject_account_id: None,
                note: None,
            },
        },
        VaultOp::PendingOpCleared { op_id },
        VaultOp::RotationStarted { scope: RotationScope::VaultKey, device_id: device },
        VaultOp::RotationFinished { scope: RotationScope::VaultKey },
    ];
    for op in ops {
        op.validate_shape().unwrap();
        round_trip(&op);
    }
}

fn round_trip<T>(value: &T)
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let mut bytes = Vec::new();
    ciborium::ser::into_writer(value, &mut bytes).unwrap();
    let decoded: T = ciborium::de::from_reader(bytes.as_slice()).unwrap();
    assert_eq!(*value, decoded);
}

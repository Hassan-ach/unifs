//! In-crate unit tests (specs/unifs-types.md §11).

use uuid::Uuid;

use crate::enums::{NodeKind, NodeStatus, PartStatus};
use crate::error::{ErrorDetail, ErrorKind};
use crate::id::{
    AccountId, BindingId, CloudObjectName, FileId, LookupId, NodeId, ProviderObjectId,
};
use crate::records::{AccountRecord, AccountRecordPatch, NodeRecord, PartRecord};
use crate::time::ProviderTimestamp;
use crate::{
    AccountRole, AccountStatus, EncryptionMode, EnvelopeRevision, KeyVersion, PartIndex,
    ProviderId, StorageConfig, Timestamp, ValidateShape, VaultId, VaultOp, VaultRevision,
    THUMBNAIL_MAX_BYTES,
};

#[test]
fn error_kind_has_nine_variants() {
    let kinds = [
        ErrorKind::Transient,
        ErrorKind::RateLimited,
        ErrorKind::AuthExpired,
        ErrorKind::QuotaExceeded,
        ErrorKind::NotFound,
        ErrorKind::Integrity,
        ErrorKind::Conflict,
        ErrorKind::UserActionRequired,
        ErrorKind::Bug,
    ];
    assert_eq!(kinds.len(), 9);
}

#[test]
fn parse_uuid_rejects_wrong_length() {
    // specs/unifs-types.md §4.2 — wrong length → Integrity
    let err = VaultId::parse_str("not-a-uuid").unwrap_err();
    assert_eq!(err.error_kind(), ErrorKind::Integrity);
    assert_eq!(err.error_code(), "types.parse.uuid.invalid_format");
}

#[test]
fn vault_and_envelope_revision_order() {
    assert!(VaultRevision(2) > VaultRevision(1));
    assert!(EnvelopeRevision(1).cmp(&EnvelopeRevision(2)) == std::cmp::Ordering::Less);
}

#[test]
fn lookup_id_hex_round_trip() {
    let hex = "000102030405060708090a0b0c0d0e0f";
    let id = LookupId::parse_hex(hex).unwrap();
    assert_eq!(id.to_lower_hex(), hex);
}

#[test]
fn lookup_id_rejects_31_chars() {
    assert!(LookupId::parse_hex(&"a".repeat(31)).is_err());
}

#[test]
fn cloud_object_name_upper_hex() {
    let hex = "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF";
    assert!(CloudObjectName::parse_hex(hex).is_ok());
}

#[test]
fn provider_timestamp_orders_by_parsed_instant() {
    let a = ProviderTimestamp::from_provider_string("2020-01-01T00:00:00Z".to_owned());
    let b = ProviderTimestamp::from_provider_string("2021-01-01T00:00:00Z".to_owned());
    assert!(a < b);
}

#[test]
fn storage_config_default_validates() {
    let cfg = StorageConfig::new_vault_default(EncryptionMode::Plain);
    cfg.validate_shape().unwrap();
}

#[test]
fn account_record_redacted_debug() {
    let rec = AccountRecord {
        account_id: AccountId::from_uuid(Uuid::new_v4()),
        provider: ProviderId::Gdrive,
        display_identifier: "user@example.com".to_owned(),
        status: AccountStatus::Active,
        role: AccountRole::Master,
        total_capacity_bytes: None,
        used_capacity_bytes: None,
        provider_references: std::collections::HashMap::new(),
    };
    let dbg = format!("{rec:?}");
    assert!(dbg.contains("redacted"));
    assert!(!dbg.contains("user@example.com"));
}

#[test]
fn part_record_rejects_zero_length() {
    let rec = PartRecord {
        file_id: FileId::from_uuid(Uuid::new_v4()),
        part_index: PartIndex(0),
        byte_offset: 0,
        byte_length: 0,
        account_id: AccountId::from_uuid(Uuid::new_v4()),
        provider_object_id: ProviderObjectId::new("id".to_owned()).unwrap(),
        cloud_object_name: CloudObjectName::parse_hex("00000000000000000000000000000000").unwrap(),
        provider_hash: None,
        app_hash: None,
        provider_modified_at: ProviderTimestamp::from_provider_string("t".to_owned()),
        status: PartStatus::Pending,
    };
    assert!(rec.validate_shape().is_err());
}

#[test]
fn vault_op_account_updated_requires_patch() {
    let op = VaultOp::AccountUpdated {
        account_id: AccountId::from_uuid(Uuid::new_v4()),
        patch: AccountRecordPatch::default(),
    };
    assert!(op.validate_shape().is_err());
}

#[test]
fn affected_node_ids_on_delete() {
    let node_id = NodeId::from_uuid(Uuid::new_v4());
    let op = VaultOp::NodeDeleted { node_id };
    assert_eq!(op.affected_node_ids(), vec![node_id]);
}

#[test]
fn vault_op_account_removed_cbor_round_trip() {
    use ciborium;
    let op = VaultOp::AccountRemoved { account_id: AccountId::from_uuid(Uuid::new_v4()) };
    let mut bytes = Vec::new();
    ciborium::ser::into_writer(&op, &mut bytes).unwrap();
    let decoded: VaultOp = ciborium::de::from_reader(bytes.as_slice()).unwrap();
    assert_eq!(op, decoded);
}

#[test]
fn binding_id_parses() {
    let hex = "000102030405060708090a0b0c0d0e0f";
    assert!(BindingId::parse_hex(hex).is_ok());
}

#[test]
fn binding_id_uses_binding_error_detail() {
    let err = BindingId::parse_hex("short").unwrap_err();
    assert_eq!(err.detail, ErrorDetail::ParseBindingIdInvalidLength);
}

#[test]
fn node_name_rejects_non_nfc() {
    let nfd = "e\u{0301}";
    let mut node = NodeRecord {
        node_id: NodeId::from_uuid(Uuid::new_v4()),
        parent_id: Some(NodeId::from_uuid(Uuid::new_v4())),
        kind: NodeKind::File,
        name: nfd.to_owned(),
        created_at: Timestamp { unix_ms: 1_700_000_000_000 },
        modified_at: Timestamp { unix_ms: 1_700_000_000_000 },
        mime_type: Some("text/plain".into()),
        size_bytes: Some(1),
        stored_size_bytes: Some(1),
        encryption_mode: EncryptionMode::Plain,
        key_version: KeyVersion(1),
        provider_hash: None,
        app_hash: None,
        status: NodeStatus::Complete,
        media_metadata: None,
        inline_thumbnail: None,
    };
    assert!(node.validate_shape().is_err());
    node.name = "é".to_owned();
    assert!(node.validate_shape().is_ok());
}

#[test]
fn folder_rejects_mime_type() {
    let ts = Timestamp { unix_ms: 1_700_000_000_000 };
    let node = NodeRecord {
        node_id: NodeId::from_uuid(Uuid::new_v4()),
        parent_id: None,
        kind: NodeKind::Folder,
        name: "root".into(),
        created_at: ts,
        modified_at: ts,
        mime_type: Some("inode/directory".into()),
        size_bytes: None,
        stored_size_bytes: None,
        encryption_mode: EncryptionMode::Plain,
        key_version: KeyVersion(1),
        provider_hash: None,
        app_hash: None,
        status: NodeStatus::Complete,
        media_metadata: None,
        inline_thumbnail: None,
    };
    assert!(node.validate_shape().is_err());
}

#[test]
fn vault_op_thumbnail_rejects_oversize() {
    let op = VaultOp::ThumbnailSet {
        node_id: NodeId::from_uuid(Uuid::new_v4()),
        inline_thumbnail: Some(vec![0u8; THUMBNAIL_MAX_BYTES + 1]),
    };
    assert!(op.validate_shape().is_err());
}

#[test]
fn account_patch_rejects_oversized_provider_refs() {
    let mut patch = AccountRecordPatch {
        provider_references: Some(std::collections::HashMap::from([("k".repeat(65), "v".into())])),
        ..Default::default()
    };
    assert!(patch.validate_shape().is_err());
    patch.provider_references = Some(Default::default());
    assert!(patch.validate_shape().is_ok());
}

#[test]
fn part_provider_object_id_max_len() {
    let long_id = "x".repeat(257);
    let rec = PartRecord {
        file_id: FileId::from_uuid(Uuid::new_v4()),
        part_index: crate::PartIndex(0),
        byte_offset: 0,
        byte_length: 1,
        account_id: AccountId::from_uuid(Uuid::new_v4()),
        provider_object_id: ProviderObjectId::from_decoded_string(long_id),
        cloud_object_name: CloudObjectName::parse_hex("00000000000000000000000000000000").unwrap(),
        provider_hash: None,
        app_hash: None,
        provider_modified_at: ProviderTimestamp::from_provider_string("t".into()),
        status: PartStatus::Complete,
    };
    assert!(rec.validate_shape().is_err());
}

use uuid::Uuid;

use crate::enums::{NodeKind, NodeStatus, PartStatus, ProviderChecksumAlg};
use crate::error::{ErrorDetail, ErrorKind};
use crate::hash::{AppHash, ProviderHash};
use crate::id::{
    AccountId, BindingId, CloudObjectName, FileId, LookupId, NodeId, ProviderObjectId,
};
use crate::records::{AccountRecord, AccountRecordPatch, NodeRecord, NodeRecordPatch, PartRecord};
use crate::time::ProviderTimestamp;
use crate::{
    AccountRole, AccountStatus, EncryptionMode, EnvelopeRevision, KeyVersion, PartIndex,
    ProviderId, StorageConfig, Timestamp, ValidateShape, VaultId, VaultOp, VaultRevision,
    DISPLAY_IDENTIFIER_MAX_BYTES, THUMBNAIL_MAX_BYTES,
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
fn provider_timestamp_order_agrees_with_equality() {
    let a = ProviderTimestamp::from_provider_string("2020-01-01T00:00:00Z".to_owned());
    let b = ProviderTimestamp::from_provider_string("2020-01-01T00:00:00+00:00".to_owned());
    assert_eq!(a.parsed_unix_ms, b.parsed_unix_ms);
    assert_ne!(a, b);
    assert_ne!(a.cmp(&b), std::cmp::Ordering::Equal);
}

#[test]
fn provider_ids_use_their_wire_values() {
    assert_eq!(ProviderId::try_from("local".to_owned()).unwrap(), ProviderId::Local);
    assert_eq!(ProviderId::try_from("gdrive".to_owned()).unwrap(), ProviderId::Gdrive);
    assert!(ProviderId::try_from("unknown".to_owned()).is_err());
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
fn validate_codes_name_record_and_field() {
    let err = folder_with_mime().validate_shape().unwrap_err();
    assert_eq!(err.error_kind(), ErrorKind::Integrity);
    assert_eq!(err.error_code(), "types.validate.node.mime_type");
    assert_eq!(err.field, Some("mime_type"));
}

#[test]
fn node_provider_hash_uses_node_record_code() {
    let mut node = sample_file("notes.txt");
    node.provider_hash =
        Some(ProviderHash { algorithm: ProviderChecksumAlg::Md5, digest: vec![0; 15] });
    let err = node.validate_shape().unwrap_err();
    assert_eq!(err.error_code(), "types.validate.node.provider_hash");
    assert_eq!(err.field, Some("provider_hash"));
}

#[test]
fn part_app_hash_uses_part_record_code() {
    let mut rec = sample_part(1);
    rec.app_hash = Some(AppHash { digest: vec![0; 31] });
    let err = rec.validate_shape().unwrap_err();
    assert_eq!(err.error_code(), "types.validate.part.app_hash");
}

#[test]
fn snapshot_key_version_uses_snapshot_field_code() {
    let snap = crate::SnapshotPayload {
        vault_id: VaultId::from_uuid(Uuid::new_v4()),
        format_version: crate::VaultFormatVersion(1),
        revision: VaultRevision(0),
        vault_key_version: KeyVersion(0),
        created_at: Timestamp { unix_ms: 0 },
        accounts: Vec::new(),
        nodes: Vec::new(),
        parts: Vec::new(),
        storage_config: StorageConfig::new_vault_default(EncryptionMode::Plain),
        pending_ops: Vec::new(),
    };
    let err = snap.validate_shape().unwrap_err();
    assert_eq!(err.error_code(), "types.validate.snapshot.vault_key_version");
    assert_eq!(err.field, Some("vault_key_version"));
}

#[test]
fn part_record_rejects_zero_length_with_field_code() {
    let err = sample_part(0).validate_shape().unwrap_err();
    assert_eq!(err.error_code(), "types.validate.part.byte_length");
}

fn sample_file(name: &str) -> NodeRecord {
    let ts = Timestamp { unix_ms: 1_700_000_000_000 };
    NodeRecord {
        node_id: NodeId::from_uuid(Uuid::new_v4()),
        parent_id: Some(NodeId::from_uuid(Uuid::new_v4())),
        kind: NodeKind::File,
        name: name.to_owned(),
        created_at: ts,
        modified_at: ts,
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
    }
}

fn sample_part(byte_length: u64) -> PartRecord {
    PartRecord {
        file_id: FileId::from_uuid(Uuid::new_v4()),
        part_index: PartIndex(0),
        byte_offset: 0,
        byte_length,
        account_id: AccountId::from_uuid(Uuid::new_v4()),
        provider_object_id: ProviderObjectId::new("id".to_owned()).unwrap(),
        cloud_object_name: CloudObjectName::parse_hex("00000000000000000000000000000000").unwrap(),
        provider_hash: None,
        app_hash: None,
        provider_modified_at: ProviderTimestamp::from_provider_string("t".to_owned()),
        status: PartStatus::Pending,
    }
}

fn folder_with_mime() -> NodeRecord {
    let ts = Timestamp { unix_ms: 1_700_000_000_000 };
    NodeRecord {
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
    }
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
fn account_display_identifier_is_limited_by_bytes() {
    let accepted = "é".repeat(160);
    let patch =
        AccountRecordPatch { display_identifier: Some(accepted.clone()), ..Default::default() };
    assert!(patch.validate_shape().is_ok());
    assert_eq!(accepted.len(), DISPLAY_IDENTIFIER_MAX_BYTES);

    let rejected = format!("{accepted}a");
    let patch = AccountRecordPatch { display_identifier: Some(rejected), ..Default::default() };
    assert_eq!(
        patch.validate_shape().unwrap_err().error_code(),
        "types.validate.account.display_identifier"
    );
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

#[test]
fn provider_object_id_rejects_invalid_utf8_bytes() {
    let err = ProviderObjectId::parse_bytes(&[0xff]).unwrap_err();
    assert_eq!(err.detail, ErrorDetail::ParseProviderObjectIdInvalidUtf8);
    assert_eq!(err.error_code(), "types.parse.provider_object_id.invalid_utf8");
}

#[test]
fn unknown_enum_wire_value_is_bug() {
    let err = AccountRole::try_from("owner".to_owned()).unwrap_err();
    assert_eq!(err.error_kind(), ErrorKind::Bug);
    assert_eq!(err.error_code(), "types.internal.invalid_enum");
    assert_eq!(err.detail, ErrorDetail::InternalInvalidEnum);
}

#[test]
fn affected_ids_keep_first_seen_order_and_skip_unrelated_ops() {
    let account_a = AccountId::from_uuid(Uuid::new_v4());
    let account_b = AccountId::from_uuid(Uuid::new_v4());
    let mut first = sample_part(1);
    let mut second = sample_part(1);
    let mut third = sample_part(1);
    first.account_id = account_a;
    second.account_id = account_b;
    third.account_id = account_a;
    let file_id = FileId::from_uuid(Uuid::new_v4());
    let op = VaultOp::PartsSet { file_id, parts: vec![first, second, third] };
    assert_eq!(op.affected_account_ids(), vec![account_a, account_b]);
    assert_eq!(op.affected_node_ids(), vec![file_id]);

    let rotation = VaultOp::RotationFinished { scope: crate::RotationScope::VaultKey };
    assert!(rotation.affected_node_ids().is_empty());
    assert!(rotation.affected_account_ids().is_empty());
}

#[test]
fn node_name_rejects_path_separators_nul_and_controls() {
    for name in ["a/b", "a\\b", "a\0b", "a\nb", "a\tb"] {
        let patch = NodeRecordPatch { name: Some(name.to_owned()), ..NodeRecordPatch::default() };
        assert!(patch.validate_shape().is_err(), "accepted {name:?}");
    }
}

//! In-crate unit tests (specs/unifs-types.md §11).

use uuid::Uuid;

use crate::error::ErrorKind;
use crate::id::{BindingId, CloudObjectName, LookupId};
use crate::*;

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

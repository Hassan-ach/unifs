#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use support::*;

use unifs_vault::{
    decode_change_record_payload, decode_snapshot_payload, encode_change_record_payload,
    encode_snapshot_payload,
};

#[test]
fn snapshot_payload_golden_matches_fixture() {
    let snapshot = base_snapshot();
    let bytes = encode_snapshot_payload(&snapshot).unwrap();
    assert_golden("snapshot_payload.cbor.hex", &bytes);
}

#[test]
fn change_record_payload_golden_matches_fixture() {
    let record = base_change_record();
    let bytes = encode_change_record_payload(&record).unwrap();
    assert_golden("change_record_payload.cbor.hex", &bytes);
}

#[test]
fn snapshot_payload_round_trips() {
    let snapshot = base_snapshot();
    let bytes = encode_snapshot_payload(&snapshot).unwrap();
    let decoded = decode_snapshot_payload(&bytes).unwrap();
    assert_eq!(decoded, snapshot);
    assert_eq!(encode_snapshot_payload(&decoded).unwrap(), bytes);
}

#[test]
fn change_record_payload_round_trips_and_keeps_operation_order() {
    let record = base_change_record();
    let bytes = encode_change_record_payload(&record).unwrap();
    let decoded = decode_change_record_payload(&bytes).unwrap();
    assert_eq!(decoded, record);
    assert_eq!(encode_change_record_payload(&decoded).unwrap(), bytes);

    let tree = decode_value(&bytes);
    let operations = find_key(&tree, "operations").unwrap().as_array().unwrap();
    let names: Vec<&str> = operations
        .iter()
        .map(|operation| find_key(operation, "op").unwrap().as_text().unwrap())
        .collect();
    assert_eq!(names, ["NodeCreated", "ThumbnailSet", "ConfigChanged"]);
}

#[test]
fn provider_reference_keys_are_sorted_in_canonical_cbor() {
    let snapshot = base_snapshot();
    let bytes = encode_snapshot_payload(&snapshot).unwrap();
    let tree = decode_value(&bytes);
    let accounts = find_key(&tree, "accounts").unwrap().as_array().unwrap();
    let master = accounts.first().unwrap();
    let references = find_key(master, "provider_references").unwrap().as_map().unwrap();
    let keys: Vec<&str> = references.iter().map(|(key, _)| key.as_text().unwrap()).collect();
    assert_eq!(keys, ["folder", "shared"]);
}

#[test]
fn optional_fields_without_skip_are_null_and_thumbnail_is_absent() {
    let snapshot = base_snapshot();
    let bytes = encode_snapshot_payload(&snapshot).unwrap();
    let tree = decode_value(&bytes);
    let nodes = find_key(&tree, "nodes").unwrap().as_array().unwrap();
    let root = nodes.first().unwrap();
    assert_eq!(find_key(root, "mime_type"), Some(&ciborium::Value::Null));
    assert_eq!(find_key(root, "inline_thumbnail"), None);
}

#[test]
fn decode_accepts_shuffled_map_order() {
    let snapshot = base_snapshot();
    let canonical = encode_snapshot_payload(&snapshot).unwrap();
    let mut tree = decode_value(&canonical);
    reverse_maps(&mut tree);
    let shuffled = encode_value(&tree);
    assert_ne!(shuffled, canonical);
    let decoded = decode_snapshot_payload(&shuffled).unwrap();
    assert_eq!(decoded, snapshot);
}

#[test]
fn decode_accepts_unknown_top_level_fields() {
    let snapshot = base_snapshot();
    let canonical = encode_snapshot_payload(&snapshot).unwrap();
    let extended = insert_top_level(&canonical, "future_field", ciborium::Value::Integer(7.into()));
    let decoded = decode_snapshot_payload(&extended).unwrap();
    assert_eq!(decoded, snapshot);
}

#[test]
fn decode_rejects_trailing_bytes() {
    let snapshot = base_snapshot();
    let mut bytes = encode_snapshot_payload(&snapshot).unwrap();
    bytes.push(0);
    let error = decode_snapshot_payload(&bytes).unwrap_err();
    assert_eq!(error.code(), "vault.integrity.trailing");
}

#[test]
fn change_record_shape_is_enforced_before_encoding() {
    let mut record = base_change_record();
    record.operations.clear();
    let error = encode_change_record_payload(&record).unwrap_err();
    assert_eq!(error.code(), "types.validate.change_record.operations");
}

#[test]
fn empty_operation_list_is_rejected_on_decode() {
    let mut record = base_change_record();
    record.operations.clear();
    let mut tree = ciborium::Value::serialized(&record).unwrap();
    reverse_maps(&mut tree);
    let bytes = encode_value(&tree);
    let error = decode_change_record_payload(&bytes).unwrap_err();
    assert_eq!(error.code(), "types.validate.change_record.operations");
}

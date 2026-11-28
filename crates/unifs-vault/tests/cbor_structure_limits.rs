#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use proptest::prelude::*;

use support::*;

use unifs_types::ErrorKind;
use unifs_vault::{decode_change_record_payload, decode_snapshot_payload, encode_snapshot_payload};

fn assert_integrity_error(bytes: &[u8], expected: &str) {
    let error = decode_snapshot_payload(bytes).unwrap_err();
    assert_eq!(error.code(), expected);
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
}

#[test]
fn empty_input_is_structural() {
    assert_integrity_error(&[], "vault.integrity.cbor_structure");
    assert_integrity_error(&[0xff], "vault.integrity.cbor_structure");
}

#[test]
fn reserved_additional_information_is_rejected() {
    for header in [0x1c, 0x1d, 0x1e, 0x3c, 0x5c, 0x7c, 0x9c, 0xbc, 0xdc, 0xfc, 0xfd, 0xfe] {
        assert_integrity_error(&[header, 0, 0, 0, 0, 0, 0, 0, 0], "vault.integrity.cbor_structure");
    }
}

#[test]
fn an_indefinite_map_break_where_a_value_belongs_is_structural() {
    assert_integrity_error(&[0xbf, 0x00, 0xff], "vault.integrity.cbor_structure");
}

#[test]
fn nested_indefinite_strings_are_structural() {
    assert_integrity_error(&[0x7f, 0x7f, 0xff, 0xff], "vault.integrity.cbor_structure");
}

#[test]
fn indefinite_maps_and_arrays_are_accepted_then_rejected_by_schema() {
    let map_error = decode_snapshot_payload(&[0xbf, 0xff]).unwrap_err();
    assert_eq!(map_error.code(), "vault.integrity.cbor");
    let array_error = decode_snapshot_payload(&[0x9f, 0xff]).unwrap_err();
    assert_eq!(array_error.code(), "vault.integrity.cbor");
}

#[test]
fn every_truncation_of_a_valid_payload_is_an_error() {
    let bytes = encode_snapshot_payload(&base_snapshot()).unwrap();
    for end in 0..bytes.len() {
        let prefix = bytes.get(..end).unwrap();
        let error = decode_snapshot_payload(prefix).unwrap_err();
        assert_eq!(error.stable_kind(), ErrorKind::Integrity, "prefix length {end}");
    }
}

#[test]
fn deep_nesting_is_rejected_before_deserialization() {
    let mut bytes = vec![0x81; 100];
    bytes.push(0x00);
    assert_integrity_error(&bytes, "vault.integrity.cbor_depth");
}

#[test]
fn item_budget_is_enforced_before_deserialization() {
    let mut bytes = vec![0x9a, 0x00, 0x0f, 0x42, 0x40];
    bytes.extend(std::iter::repeat_n(0u8, 1_000_000));
    assert_integrity_error(&bytes, "vault.integrity.cbor_limit");
}

#[test]
fn a_string_length_beyond_the_input_is_structural() {
    assert_integrity_error(&[0x5a, 0x00, 0x00, 0x00, 0x10, 0x00], "vault.integrity.cbor_structure");
}

#[test]
fn an_array_count_beyond_the_input_is_structural() {
    assert_integrity_error(&[0x9a, 0x00, 0x00, 0x00, 0x10], "vault.integrity.cbor_structure");
}

#[test]
fn indefinite_string_chunks_must_match_the_major_type() {
    let bytes = [0x7f, 0x41, 0x00, 0xff];
    assert_integrity_error(&bytes, "vault.integrity.cbor_structure");
}

proptest! {
    #[test]
    fn arbitrary_bytes_never_panic_snapshot_decode(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
        let _ = decode_snapshot_payload(&bytes);
    }

    #[test]
    fn arbitrary_bytes_never_panic_change_decode(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
        let _ = decode_change_record_payload(&bytes);
    }
}

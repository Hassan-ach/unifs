#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{decoded, round_trip};
use unifs_protocol::{RecoveryKeySet, SecretString};

fn keys() -> [SecretString; 5] {
    [
        SecretString::new("alpha-key-0001"),
        SecretString::new("bravo-key-0002"),
        SecretString::new("charlie-key-0003"),
        SecretString::new("delta-key-0004"),
        SecretString::new("echo-key-0005"),
    ]
}

fn cbor<T: serde::Serialize>(value: &T) -> Vec<u8> {
    let mut bytes = Vec::new();
    ciborium::into_writer(value, &mut bytes).unwrap();
    bytes
}

#[test]
fn five_keys_are_owned_and_exposed_in_order() {
    let set = RecoveryKeySet::new(keys());
    let exposed: Vec<&str> = set.keys().iter().map(SecretString::expose_secret).collect();
    assert_eq!(
        exposed,
        ["alpha-key-0001", "bravo-key-0002", "charlie-key-0003", "delta-key-0004", "echo-key-0005"]
    );
}

#[test]
fn set_debug_never_contains_a_key_value() {
    let rendered = format!("{:?}", RecoveryKeySet::new(keys()));
    assert!(rendered.contains("[redacted]"));
    for secret in keys() {
        assert!(!rendered.contains(secret.expose_secret()));
    }
}

#[test]
fn key_set_round_trips_through_its_transparent_array_form() {
    let set = RecoveryKeySet::new(keys());
    round_trip(&set);
    let restored: RecoveryKeySet = decoded(&set);
    assert_eq!(restored.keys().len(), 5);
    for (left, right) in restored.keys().iter().zip(keys().iter()) {
        assert_eq!(left.expose_secret(), right.expose_secret());
    }
}

#[test]
fn key_set_encodes_as_the_plain_array_of_strings() {
    let set = RecoveryKeySet::new(keys());
    let plain = [
        "alpha-key-0001".to_owned(),
        "bravo-key-0002".to_owned(),
        "charlie-key-0003".to_owned(),
        "delta-key-0004".to_owned(),
        "echo-key-0005".to_owned(),
    ];
    assert_eq!(cbor(&set), cbor(&plain));
}

#[test]
fn decode_rejects_a_set_that_is_not_exactly_five_keys() {
    let four = vec!["a", "b", "c", "d"];
    let six = vec!["a", "b", "c", "d", "e", "f"];
    let four_bytes = cbor(&four);
    let six_bytes = cbor(&six);
    assert!(ciborium::from_reader::<RecoveryKeySet, _>(four_bytes.as_slice()).is_err());
    assert!(ciborium::from_reader::<RecoveryKeySet, _>(six_bytes.as_slice()).is_err());
}

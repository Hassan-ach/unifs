#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use unifs_crypto::{decode_keys_blob, encode_keys_blob, EnvelopeKeys, KeyPurpose, SecretKey};
use unifs_types::KeyVersion;

fn lists() -> EnvelopeKeys {
    EnvelopeKeys::new(
        vec![
            unifs_crypto::VersionedKey::new(KeyVersion(1), SecretKey::from_bytes([0x11; 32])),
            unifs_crypto::VersionedKey::new(KeyVersion(2), SecretKey::from_bytes([0x22; 32])),
        ],
        vec![unifs_crypto::VersionedKey::new(KeyVersion(1), SecretKey::from_bytes([0x33; 32]))],
    )
    .unwrap()
}

fn single_list() -> EnvelopeKeys {
    EnvelopeKeys::new(
        vec![unifs_crypto::VersionedKey::new(KeyVersion(1), SecretKey::from_bytes([0x44; 32]))],
        vec![unifs_crypto::VersionedKey::new(KeyVersion(1), SecretKey::from_bytes([0x55; 32]))],
    )
    .unwrap()
}

#[test]
fn key_lists_round_trip_through_the_credential_store_blob() {
    let keys = lists();
    let blob = encode_keys_blob(&keys).unwrap();
    assert!(!blob.is_empty());
    assert!(blob.len() < 4096);
    let decoded = decode_keys_blob(blob.expose()).unwrap();
    assert_eq!(decoded.vault_keys().len(), 2);
    assert_eq!(decoded.file_keys().len(), 1);
    assert_eq!(decoded.vault_keys()[0].version(), KeyVersion(1));
    assert!(decoded
        .key_for_version(KeyPurpose::Vault, KeyVersion(2))
        .unwrap()
        .ct_eq(&SecretKey::from_bytes([0x22; 32])));
    assert!(decoded
        .key_for_version(KeyPurpose::File, KeyVersion(1))
        .unwrap()
        .ct_eq(&SecretKey::from_bytes([0x33; 32])));
}

#[test]
fn blob_encoding_is_stable_and_deterministic() {
    let first = encode_keys_blob(&lists()).unwrap();
    let second = encode_keys_blob(&lists()).unwrap();
    assert_eq!(first.expose(), second.expose());
    let other = encode_keys_blob(&single_list()).unwrap();
    assert_ne!(first.expose(), other.expose());
}

#[test]
fn an_oversized_blob_is_rejected_before_decoding() {
    let oversized = vec![0u8; 4097];
    assert_eq!(decode_keys_blob(&oversized).unwrap_err().code(), "crypto.integrity.body_too_large");
}

#[test]
fn a_missing_version_is_reported_as_a_key_version_error() {
    let keys = lists();
    assert_eq!(
        keys.key_for_version(KeyPurpose::Vault, KeyVersion(9)).unwrap_err().code(),
        "crypto.integrity.key_version"
    );
    assert_eq!(
        keys.key_for_version(KeyPurpose::File, KeyVersion(2)).unwrap_err().code(),
        "crypto.integrity.key_version"
    );
}

#[test]
fn key_list_shape_rules_are_enforced_on_construction() {
    let key = || SecretKey::from_bytes([1u8; 32]);
    let version = KeyVersion(1);
    assert_eq!(
        EnvelopeKeys::new(vec![], vec![unifs_crypto::VersionedKey::new(version, key())])
            .unwrap_err()
            .code(),
        "crypto.integrity.envelope_shape"
    );
    assert_eq!(
        EnvelopeKeys::new(
            vec![
                unifs_crypto::VersionedKey::new(version, key()),
                unifs_crypto::VersionedKey::new(KeyVersion(2), key()),
                unifs_crypto::VersionedKey::new(KeyVersion(3), key()),
            ],
            vec![unifs_crypto::VersionedKey::new(version, key())],
        )
        .unwrap_err()
        .code(),
        "crypto.integrity.envelope_shape"
    );
    assert_eq!(
        EnvelopeKeys::new(vec![unifs_crypto::VersionedKey::new(version, key())], vec![])
            .unwrap_err()
            .code(),
        "crypto.integrity.envelope_shape"
    );
    assert_eq!(
        EnvelopeKeys::new(
            vec![unifs_crypto::VersionedKey::new(version, key())],
            vec![
                unifs_crypto::VersionedKey::new(version, key()),
                unifs_crypto::VersionedKey::new(KeyVersion(2), key()),
            ],
        )
        .unwrap_err()
        .code(),
        "crypto.integrity.envelope_shape"
    );
    assert_eq!(
        EnvelopeKeys::new(
            vec![unifs_crypto::VersionedKey::new(KeyVersion(0), key())],
            vec![unifs_crypto::VersionedKey::new(version, key())],
        )
        .unwrap_err()
        .code(),
        "crypto.integrity.envelope_shape"
    );
    assert_eq!(
        EnvelopeKeys::new(
            vec![
                unifs_crypto::VersionedKey::new(version, key()),
                unifs_crypto::VersionedKey::new(version, key()),
            ],
            vec![unifs_crypto::VersionedKey::new(version, key())],
        )
        .unwrap_err()
        .code(),
        "crypto.integrity.envelope_shape"
    );
}

#[test]
fn key_list_debug_shows_versions_only() {
    let rendered = format!("{:?}", lists());
    assert!(rendered.contains("vault_versions"));
    assert!(rendered.contains('2'));
    assert!(!rendered.contains("111111"));
    assert!(!rendered.contains("17, 17"));
}

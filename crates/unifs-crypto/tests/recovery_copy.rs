#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod fixtures;

use unifs_crypto::{
    open_recovery_copy, seal_recovery_copy, EnvelopeKeys, Error, KeyPurpose, RecoveryKey,
    SecretKey, VersionedKey,
};
use unifs_support::test_util::FixedSeedRng;
use unifs_types::KeyVersion;

fn recovery_key() -> RecoveryKey {
    RecoveryKey::from_secret_bytes(fixtures::hex32(&fixtures::value(
        "key_schedule.txt",
        "recovery_secret",
    )))
}

fn other_recovery_key() -> RecoveryKey {
    RecoveryKey::from_secret_bytes([0x24; 32])
}

fn keys() -> EnvelopeKeys {
    EnvelopeKeys::new(
        vec![VersionedKey::new(KeyVersion(1), SecretKey::from_bytes([0x11; 32]))],
        vec![VersionedKey::new(KeyVersion(1), SecretKey::from_bytes([0x22; 32]))],
    )
    .unwrap()
}

fn seal(recovery: &RecoveryKey, seed: u64) -> Vec<u8> {
    seal_recovery_copy(&keys(), recovery, &mut FixedSeedRng::new(seed)).unwrap()
}

#[test]
fn a_recovery_copy_round_trips_to_the_same_key_lists() {
    let sealed = seal(&recovery_key(), 1);
    assert!(sealed.len() > 30 + 16);
    let opened = open_recovery_copy(&sealed, &recovery_key()).unwrap();
    assert_eq!(opened.vault_keys().len(), 1);
    assert_eq!(opened.file_keys().len(), 1);
    assert!(opened
        .key_for_version(KeyPurpose::Vault, KeyVersion(1))
        .unwrap()
        .ct_eq(&SecretKey::from_bytes([0x11; 32])));
    assert!(opened
        .key_for_version(KeyPurpose::File, KeyVersion(1))
        .unwrap()
        .ct_eq(&SecretKey::from_bytes([0x22; 32])));
}

#[test]
fn the_header_is_unfr_with_version_one() {
    let sealed = seal(&recovery_key(), 2);
    assert_eq!(&sealed[..4], b"UNFR");
    assert_eq!(&sealed[4..6], &1u16.to_be_bytes());
}

#[test]
fn another_recovery_key_cannot_open_the_copy() {
    let sealed = seal(&recovery_key(), 3);
    assert_eq!(open_recovery_copy(&sealed, &other_recovery_key()).unwrap_err(), Error::Aead);
}

#[test]
fn truncation_is_rejected_at_the_header_and_the_tag() {
    let sealed = seal(&recovery_key(), 4);
    for length in [0usize, 1, 29] {
        assert_eq!(
            open_recovery_copy(&sealed[..length], &recovery_key()).unwrap_err(),
            Error::Truncated,
            "length {length}"
        );
    }
    for length in 30..46 {
        assert_eq!(
            open_recovery_copy(&sealed[..length], &recovery_key()).unwrap_err(),
            Error::Truncated,
            "length {length}"
        );
    }
}

#[test]
fn bad_magic_and_version_are_reported_before_authentication() {
    let sealed = seal(&recovery_key(), 5);
    let mut bad_magic = sealed.clone();
    bad_magic[0] = b'X';
    assert_eq!(open_recovery_copy(&bad_magic, &recovery_key()).unwrap_err(), Error::Magic);
    let mut bad_version = sealed.clone();
    bad_version[4..6].copy_from_slice(&2u16.to_be_bytes());
    assert_eq!(
        open_recovery_copy(&bad_version, &recovery_key()).unwrap_err(),
        Error::FormatVersion
    );
}

#[test]
fn tampering_with_a_copy_field_breaks_the_tag() {
    let sealed = seal(&recovery_key(), 6);
    for position in [6usize, 29, 30, sealed.len() - 1] {
        let mut crafted = sealed.clone();
        crafted[position] ^= 0x01;
        assert_eq!(
            open_recovery_copy(&crafted, &recovery_key()).unwrap_err(),
            Error::Aead,
            "position {position}"
        );
    }
}

#[test]
fn an_oversized_copy_body_is_rejected_before_decoding() {
    let mut sealed = seal(&recovery_key(), 7);
    sealed.extend(std::iter::repeat_n(0u8, 4096));
    assert_eq!(open_recovery_copy(&sealed, &recovery_key()).unwrap_err(), Error::BodyTooLarge);
}

#[test]
fn the_pinned_copy_matches_the_format_golden() {
    let sealed = seal(&recovery_key(), 8);
    let golden = fixtures::hex(&fixtures::value("recovery_copy_golden.hex", "copy"));
    assert_eq!(sealed, golden);
}

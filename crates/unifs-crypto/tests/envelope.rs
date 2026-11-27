#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod fixtures;

use unifs_crypto::{
    open_envelope, open_envelope_header, seal_envelope, Argon2Limits, Argon2Policy, EnvelopeKeys,
    Error, KeyPurpose, SecretKey, VersionedKey,
};
use unifs_support::test_util::FixedSeedRng;
use unifs_support::AppConfig;
use unifs_types::{EnvelopeRevision, KeyVersion};

const PASSWORD: &[u8] = b"correct horse battery staple";
const REVISION: EnvelopeRevision = EnvelopeRevision(7);

fn limits() -> Argon2Limits {
    Argon2Limits::from_config(&AppConfig::defaults())
}

fn policy() -> Argon2Policy {
    Argon2Policy::new(19456, 2, 1)
}

fn keys() -> EnvelopeKeys {
    EnvelopeKeys::new(
        vec![VersionedKey::new(KeyVersion(1), SecretKey::from_bytes([0x11; 32]))],
        vec![VersionedKey::new(KeyVersion(1), SecretKey::from_bytes([0x22; 32]))],
    )
    .unwrap()
}

fn two_vault_keys() -> EnvelopeKeys {
    EnvelopeKeys::new(
        vec![
            VersionedKey::new(KeyVersion(1), SecretKey::from_bytes([0x11; 32])),
            VersionedKey::new(KeyVersion(2), SecretKey::from_bytes([0x33; 32])),
        ],
        vec![VersionedKey::new(KeyVersion(1), SecretKey::from_bytes([0x22; 32]))],
    )
    .unwrap()
}

fn seal(keys: &EnvelopeKeys, seed: u64) -> Vec<u8> {
    seal_envelope(PASSWORD, REVISION, keys, &policy(), &limits(), &mut FixedSeedRng::new(seed))
        .unwrap()
}

#[test]
fn an_envelope_round_trips_with_its_revision_and_both_key_lists() {
    let sealed = seal(&keys(), 1);
    assert!(sealed.len() > 67 + 16);
    let opened = open_envelope(PASSWORD, &sealed, &limits()).unwrap();
    assert_eq!(opened.revision(), REVISION);
    assert_eq!(opened.keys().vault_keys().len(), 1);
    assert!(opened
        .keys()
        .key_for_version(KeyPurpose::Vault, KeyVersion(1))
        .unwrap()
        .ct_eq(&SecretKey::from_bytes([0x11; 32])));
    assert!(opened
        .keys()
        .key_for_version(KeyPurpose::File, KeyVersion(1))
        .unwrap()
        .ct_eq(&SecretKey::from_bytes([0x22; 32])));
}

#[test]
fn a_rotation_envelope_carries_two_vault_keys() {
    let opened = open_envelope(PASSWORD, &seal(&two_vault_keys(), 2), &limits()).unwrap();
    assert_eq!(opened.keys().vault_keys().len(), 2);
    assert!(opened
        .keys()
        .key_for_version(KeyPurpose::Vault, KeyVersion(2))
        .unwrap()
        .ct_eq(&SecretKey::from_bytes([0x33; 32])));
}

#[test]
fn the_header_view_exposes_only_the_public_fields() {
    let sealed = seal(&keys(), 3);
    let header = open_envelope_header(&sealed).unwrap();
    assert_eq!(header.revision(), REVISION);
    assert_eq!(header.policy(), policy());
    assert_eq!(header.salt().len(), 16);
    assert_eq!(header.nonce().len(), 24);
    assert_ne!(header.salt(), &[0u8; 16]);
    assert_ne!(header.nonce(), &[0u8; 24]);
}

#[test]
fn the_wrong_password_fails_authentication() {
    let sealed = seal(&keys(), 4);
    assert_eq!(open_envelope(b"wrong password", &sealed, &limits()).unwrap_err(), Error::Aead);
}

#[test]
fn truncation_at_each_header_boundary_is_rejected_as_truncated() {
    let sealed = seal(&keys(), 5);
    for length in 0..67 {
        let error = open_envelope(PASSWORD, &sealed[..length], &limits()).unwrap_err();
        assert_eq!(error, Error::Truncated, "length {length}");
    }
    for length in 0..16 {
        let error = open_envelope(PASSWORD, &sealed[..67 + length], &limits()).unwrap_err();
        assert_eq!(error, Error::Truncated, "body length {length}");
    }
}

#[test]
fn magic_version_and_kdf_id_are_checked_before_derivation() {
    let sealed = seal(&keys(), 6);
    let mut bad_magic = sealed.clone();
    bad_magic[0] = b'X';
    assert_eq!(open_envelope(PASSWORD, &bad_magic, &limits()).unwrap_err(), Error::Magic);

    let mut bad_version = sealed.clone();
    bad_version[4..6].copy_from_slice(&2u16.to_be_bytes());
    assert_eq!(open_envelope(PASSWORD, &bad_version, &limits()).unwrap_err(), Error::FormatVersion);

    let mut bad_kdf = sealed.clone();
    bad_kdf[14] = 2;
    assert_eq!(open_envelope(PASSWORD, &bad_kdf, &limits()).unwrap_err(), Error::KdfId);
}

#[test]
fn out_of_range_header_parameters_are_rejected_before_derivation() {
    let sealed = seal(&keys(), 7);
    for (offset, bytes) in [
        (15usize, 19455u32.to_be_bytes()),
        (15, 524289u32.to_be_bytes()),
        (19, 1u32.to_be_bytes()),
        (19, 11u32.to_be_bytes()),
        (23, 0u32.to_be_bytes()),
        (23, 17u32.to_be_bytes()),
    ] {
        let mut crafted = sealed.clone();
        crafted[offset..offset + 4].copy_from_slice(&bytes);
        assert_eq!(
            open_envelope(PASSWORD, &crafted, &limits()).unwrap_err(),
            Error::KdfBounds,
            "offset {offset} bytes {bytes:?}"
        );
    }
}

#[test]
fn an_oversized_body_is_rejected_before_decoding() {
    let mut sealed = seal(&keys(), 8);
    sealed.extend(std::iter::repeat_n(0u8, 4096));
    assert_eq!(open_envelope(PASSWORD, &sealed, &limits()).unwrap_err(), Error::BodyTooLarge);
}

#[test]
fn tampering_with_any_authenticated_field_breaks_the_tag() {
    let sealed = seal(&keys(), 9);
    let positions = [6usize, 18, 27, 43, 66, 67, sealed.len() - 1];
    for position in positions {
        let mut crafted = sealed.clone();
        crafted[position] ^= 0x01;
        assert_eq!(
            open_envelope(PASSWORD, &crafted, &limits()).unwrap_err(),
            Error::Aead,
            "position {position}"
        );
    }
}

#[test]
fn the_pinned_envelope_matches_the_format_golden() {
    let sealed = seal(&keys(), 10);
    let golden = fixtures::hex(&fixtures::value("envelope_golden.hex", "envelope"));
    assert_eq!(sealed, golden);
}

#[test]
fn sealing_refuses_an_out_of_range_policy() {
    let error = seal_envelope(
        PASSWORD,
        REVISION,
        &keys(),
        &Argon2Policy::new(65536, 3, 0),
        &limits(),
        &mut FixedSeedRng::new(1),
    )
    .unwrap_err();
    assert_eq!(error, Error::KdfBounds);
}

#[test]
fn an_opened_envelope_can_release_its_keys_and_redacts_its_debug() {
    let opened = open_envelope(PASSWORD, &seal(&keys(), 11), &limits()).unwrap();
    let rendered = format!("{opened:?}");
    assert!(rendered.contains("OpenedEnvelope"));
    assert!(!rendered.contains("111111"));
    let keys = opened.into_keys();
    assert_eq!(keys.vault_keys().len(), 1);
}

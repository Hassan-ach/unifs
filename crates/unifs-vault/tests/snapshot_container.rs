#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use support::*;

use unifs_crypto::{
    compress_vault_object, encrypt_container, ContainerContentType, ContainerHeader, SecretKey,
};
use unifs_support::test_util::FailingRng;
use unifs_support::test_util::FixedSeedRng;
use unifs_types::{BindingId, ErrorKind, KeyVersion, VaultId, VaultRevision};

use unifs_vault::{
    decode_snapshot, encode_snapshot, encode_snapshot_payload, DecodeLimits, EncodeOptions,
    SnapshotObjectName,
};

fn test_key() -> SecretKey {
    SecretKey::from_bytes([0x42; 32])
}

fn other_key() -> SecretKey {
    SecretKey::from_bytes([0x43; 32])
}

fn segment_size() -> u32 {
    64
}

fn options() -> EncodeOptions {
    EncodeOptions::new(segment_size(), 3)
}

fn limits() -> DecodeLimits {
    DecodeLimits::new(1_000_000)
}

fn other_vault_id() -> VaultId {
    VaultId::from_uuid(uuid::Uuid::from_u128(2))
}

fn snapshot_name() -> SnapshotObjectName {
    SnapshotObjectName::new(VaultRevision(1))
}

fn seal_payload(
    payload: &unifs_types::SnapshotPayload,
    binding_vault: VaultId,
    binding_revision: u64,
    key_version: KeyVersion,
    key: &SecretKey,
    seed: u64,
) -> Vec<u8> {
    let logical = encode_snapshot_payload(payload).unwrap();
    let compressed = compress_vault_object(&logical, 3).unwrap();
    let mut rng = FixedSeedRng::new(seed);
    let header = ContainerHeader::new(
        ContainerContentType::Snapshot,
        key_version,
        segment_size(),
        BindingId::from_bytes(binding_vault.wire_bytes()),
        binding_revision,
        &mut rng,
    )
    .unwrap();
    encrypt_container(key, &header, &compressed).unwrap()
}

#[test]
fn encode_and_decode_options_expose_their_values() {
    assert_eq!(options().segment_size(), 64);
    assert_eq!(options().zstd_level(), 3);
    assert_eq!(limits().max_plaintext_bytes(), 1_000_000);
}

#[test]
fn snapshot_round_trips_through_the_container() {
    let snapshot = base_snapshot();
    let bytes = encode_snapshot(
        &snapshot_name(),
        &snapshot,
        &test_key(),
        &options(),
        &mut FixedSeedRng::new(5),
    )
    .unwrap();
    let decoded =
        decode_snapshot(&snapshot_name(), &test_key(), vault_id(), &bytes, &limits()).unwrap();
    assert_eq!(decoded, snapshot);
}

#[test]
fn snapshot_container_golden_matches_fixture() {
    let snapshot = base_snapshot();
    let bytes = encode_snapshot(
        &snapshot_name(),
        &snapshot,
        &test_key(),
        &options(),
        &mut FixedSeedRng::new(7),
    )
    .unwrap();
    assert_golden("snapshot_container.hex", &bytes);
}

#[test]
fn wrong_key_fails_authentication() {
    let snapshot = base_snapshot();
    let bytes = encode_snapshot(
        &snapshot_name(),
        &snapshot,
        &test_key(),
        &options(),
        &mut FixedSeedRng::new(5),
    )
    .unwrap();
    let error =
        decode_snapshot(&snapshot_name(), &other_key(), vault_id(), &bytes, &limits()).unwrap_err();
    assert_eq!(error.code(), "crypto.integrity.aead");
}

#[test]
fn wrong_object_name_revision_fails_binding() {
    let snapshot = base_snapshot();
    let bytes = encode_snapshot(
        &snapshot_name(),
        &snapshot,
        &test_key(),
        &options(),
        &mut FixedSeedRng::new(5),
    )
    .unwrap();
    let wrong_name = SnapshotObjectName::new(VaultRevision(2));
    let error =
        decode_snapshot(&wrong_name, &test_key(), vault_id(), &bytes, &limits()).unwrap_err();
    assert_eq!(error.code(), "crypto.integrity.binding");
}

#[test]
fn wrong_vault_fails_binding() {
    let snapshot = base_snapshot();
    let bytes = encode_snapshot(
        &snapshot_name(),
        &snapshot,
        &test_key(),
        &options(),
        &mut FixedSeedRng::new(5),
    )
    .unwrap();
    let error = decode_snapshot(&snapshot_name(), &test_key(), other_vault_id(), &bytes, &limits())
        .unwrap_err();
    assert_eq!(error.code(), "crypto.integrity.binding");
}

#[test]
fn a_file_container_is_rejected_as_a_snapshot() {
    let logical = encode_snapshot_payload(&base_snapshot()).unwrap();
    let mut rng = FixedSeedRng::new(5);
    let header = ContainerHeader::new(
        ContainerContentType::File,
        KeyVersion(1),
        segment_size(),
        BindingId::from_bytes(vault_id().wire_bytes()),
        1,
        &mut rng,
    )
    .unwrap();
    let bytes = encrypt_container(&test_key(), &header, &logical).unwrap();
    let error =
        decode_snapshot(&snapshot_name(), &test_key(), vault_id(), &bytes, &limits()).unwrap_err();
    assert_eq!(error.code(), "vault.integrity.content_type");
}

#[test]
fn encoding_rejects_a_name_that_disagrees_with_the_payload_revision() {
    let snapshot = base_snapshot();
    let name = SnapshotObjectName::new(VaultRevision(2));
    let error =
        encode_snapshot(&name, &snapshot, &test_key(), &options(), &mut FixedSeedRng::new(5))
            .unwrap_err();
    assert_eq!(error.code(), "vault.encode.revision");
    assert_eq!(error.stable_kind(), ErrorKind::Bug);
}

#[test]
fn decoding_checks_the_payload_revision_after_binding() {
    let mut snapshot = base_snapshot();
    snapshot.revision = VaultRevision(2);
    let bytes = seal_payload(&snapshot, vault_id(), 1, KeyVersion(1), &test_key(), 5);
    let error =
        decode_snapshot(&snapshot_name(), &test_key(), vault_id(), &bytes, &limits()).unwrap_err();
    assert_eq!(error.code(), "vault.integrity.revision");
}

#[test]
fn decoding_checks_the_payload_vault_id() {
    let mut snapshot = base_snapshot();
    snapshot.vault_id = other_vault_id();
    let bytes = seal_payload(&snapshot, vault_id(), 1, KeyVersion(1), &test_key(), 5);
    let error =
        decode_snapshot(&snapshot_name(), &test_key(), vault_id(), &bytes, &limits()).unwrap_err();
    assert_eq!(error.code(), "vault.integrity.vault_id");
}

#[test]
fn decoding_checks_the_payload_key_version_against_the_header() {
    let mut snapshot = base_snapshot();
    snapshot.vault_key_version = KeyVersion(2);
    let bytes = seal_payload(&snapshot, vault_id(), 1, KeyVersion(1), &test_key(), 5);
    let error =
        decode_snapshot(&snapshot_name(), &test_key(), vault_id(), &bytes, &limits()).unwrap_err();
    assert_eq!(error.code(), "vault.integrity.key_version");
}

#[test]
fn truncated_objects_are_rejected() {
    let bytes = encode_snapshot(
        &snapshot_name(),
        &base_snapshot(),
        &test_key(),
        &options(),
        &mut FixedSeedRng::new(5),
    )
    .unwrap();
    for end in [0, 1, 56, 57, 58] {
        let prefix = bytes.get(..end).unwrap();
        let error = decode_snapshot(&snapshot_name(), &test_key(), vault_id(), prefix, &limits())
            .unwrap_err();
        assert_eq!(error.stable_kind(), ErrorKind::Integrity, "prefix length {end}");
    }
    let short_tag = bytes.get(..65).unwrap();
    let error = decode_snapshot(&snapshot_name(), &test_key(), vault_id(), short_tag, &limits())
        .unwrap_err();
    assert_eq!(error.code(), "crypto.integrity.truncated");
    let without_tag = bytes.get(..bytes.len() - 1).unwrap();
    let error = decode_snapshot(&snapshot_name(), &test_key(), vault_id(), without_tag, &limits())
        .unwrap_err();
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
}

#[test]
fn every_header_bit_flip_is_rejected() {
    let bytes = encode_snapshot(
        &snapshot_name(),
        &base_snapshot(),
        &test_key(),
        &options(),
        &mut FixedSeedRng::new(5),
    )
    .unwrap();
    for position in 0..57 {
        let mut tampered = bytes.clone();
        let byte = tampered.get_mut(position).unwrap();
        *byte ^= 1;
        let error =
            decode_snapshot(&snapshot_name(), &test_key(), vault_id(), &tampered, &limits())
                .unwrap_err();
        assert_eq!(error.stable_kind(), ErrorKind::Integrity, "header byte {position}");
    }
}

#[test]
fn ciphertext_tampering_is_rejected() {
    let bytes = encode_snapshot(
        &snapshot_name(),
        &base_snapshot(),
        &test_key(),
        &options(),
        &mut FixedSeedRng::new(5),
    )
    .unwrap();
    for position in [57, 80, bytes.len() - 1] {
        let mut tampered = bytes.clone();
        let byte = tampered.get_mut(position).unwrap();
        *byte ^= 1;
        let error =
            decode_snapshot(&snapshot_name(), &test_key(), vault_id(), &tampered, &limits())
                .unwrap_err();
        assert_eq!(error.stable_kind(), ErrorKind::Integrity, "ciphertext byte {position}");
    }
}

#[test]
fn decompression_is_bounded_by_the_caller_limit() {
    let bytes = encode_snapshot(
        &snapshot_name(),
        &base_snapshot(),
        &test_key(),
        &options(),
        &mut FixedSeedRng::new(5),
    )
    .unwrap();
    let error =
        decode_snapshot(&snapshot_name(), &test_key(), vault_id(), &bytes, &DecodeLimits::new(8))
            .unwrap_err();
    assert_eq!(error.code(), "crypto.integrity.compression_bound");
}

#[test]
fn a_zero_decode_limit_is_a_caller_error() {
    let bytes = encode_snapshot(
        &snapshot_name(),
        &base_snapshot(),
        &test_key(),
        &options(),
        &mut FixedSeedRng::new(5),
    )
    .unwrap();
    let error =
        decode_snapshot(&snapshot_name(), &test_key(), vault_id(), &bytes, &DecodeLimits::new(0))
            .unwrap_err();
    assert_eq!(error.code(), "vault.decode.limit");
    assert_eq!(error.stable_kind(), ErrorKind::Bug);
}

#[test]
fn rng_failure_is_reported() {
    let error = encode_snapshot(
        &snapshot_name(),
        &base_snapshot(),
        &test_key(),
        &options(),
        &mut FailingRng,
    )
    .unwrap_err();
    assert_eq!(error.code(), "crypto.rng.entropy_unavailable");
}

#[test]
fn segment_size_bounds_are_enforced() {
    let error = encode_snapshot(
        &snapshot_name(),
        &base_snapshot(),
        &test_key(),
        &EncodeOptions::new(0, 3),
        &mut FixedSeedRng::new(5),
    )
    .unwrap_err();
    assert_eq!(error.code(), "crypto.integrity.segment_size");
}

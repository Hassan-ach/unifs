#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use support::*;

use unifs_crypto::{
    compress_vault_object, encrypt_container, ContainerContentType, ContainerHeader, SecretKey,
};
use unifs_support::test_util::{FailingRng, FixedSeedRng};
use unifs_types::{BindingId, ChangeRecordHeader, ErrorKind, KeyVersion, VaultId, VaultRevision};

use unifs_vault::{
    decode_change_record, encode_change_record, encode_change_record_payload, encode_snapshot,
    ChangeRecordName, DecodeLimits, EncodeOptions, SnapshotObjectName,
};

fn test_key() -> SecretKey {
    SecretKey::from_bytes([0x42; 32])
}

fn options() -> EncodeOptions {
    EncodeOptions::new(64, 3)
}

fn limits() -> DecodeLimits {
    DecodeLimits::new(1_000_000)
}

fn change_name() -> ChangeRecordName {
    ChangeRecordName::from_suffix(VaultRevision(2), [0x0a, 0x1b, 0x2c, 0x3d])
}

fn other_vault_id() -> VaultId {
    VaultId::from_uuid(uuid::Uuid::from_u128(2))
}

fn seal_payload(
    record: &ChangeRecordHeader,
    binding_vault: VaultId,
    binding_revision: u64,
    key_version: KeyVersion,
    key: &SecretKey,
    seed: u64,
) -> Vec<u8> {
    let logical = encode_change_record_payload(record).unwrap();
    let compressed = compress_vault_object(&logical, 3).unwrap();
    let mut rng = FixedSeedRng::new(seed);
    let header = ContainerHeader::new(
        ContainerContentType::ChangeRecord,
        key_version,
        64,
        BindingId::from_bytes(binding_vault.wire_bytes()),
        binding_revision,
        &mut rng,
    )
    .unwrap();
    encrypt_container(key, &header, &compressed).unwrap()
}

#[test]
fn change_record_round_trips_through_the_container() {
    let record = base_change_record();
    let bytes = encode_change_record(
        &change_name(),
        &record,
        &test_key(),
        KeyVersion(1),
        &options(),
        &mut FixedSeedRng::new(6),
    )
    .unwrap();
    let decoded = decode_change_record(
        &change_name(),
        &test_key(),
        KeyVersion(1),
        vault_id(),
        &bytes,
        &limits(),
    )
    .unwrap();
    assert_eq!(decoded, record);
}

#[test]
fn change_record_container_golden_matches_fixture() {
    let bytes = encode_change_record(
        &change_name(),
        &base_change_record(),
        &test_key(),
        KeyVersion(1),
        &options(),
        &mut FixedSeedRng::new(9),
    )
    .unwrap();
    assert_golden("change_record_container.hex", &bytes);
}

#[test]
fn encoding_rejects_a_name_that_disagrees_with_the_record_revision() {
    let name = ChangeRecordName::from_suffix(VaultRevision(3), [0; 4]);
    let error = encode_change_record(
        &name,
        &base_change_record(),
        &test_key(),
        KeyVersion(1),
        &options(),
        &mut FixedSeedRng::new(6),
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.encode.revision");
    assert_eq!(error.stable_kind(), ErrorKind::Bug);
}

#[test]
fn encoding_rejects_a_record_whose_base_is_not_below_its_revision() {
    let mut record = base_change_record();
    record.base_revision = VaultRevision(2);
    let error = encode_change_record(
        &change_name(),
        &record,
        &test_key(),
        KeyVersion(1),
        &options(),
        &mut FixedSeedRng::new(6),
    )
    .unwrap_err();
    assert_eq!(error.code(), "types.validate.change_record.base_revision");
}

#[test]
fn wrong_key_fails_authentication() {
    let bytes = encode_change_record(
        &change_name(),
        &base_change_record(),
        &test_key(),
        KeyVersion(1),
        &options(),
        &mut FixedSeedRng::new(6),
    )
    .unwrap();
    let error = decode_change_record(
        &change_name(),
        &SecretKey::from_bytes([0x43; 32]),
        KeyVersion(1),
        vault_id(),
        &bytes,
        &limits(),
    )
    .unwrap_err();
    assert_eq!(error.code(), "crypto.integrity.aead");
}

#[test]
fn wrong_key_version_is_rejected_before_decryption() {
    let bytes = encode_change_record(
        &change_name(),
        &base_change_record(),
        &test_key(),
        KeyVersion(1),
        &options(),
        &mut FixedSeedRng::new(6),
    )
    .unwrap();
    let error = decode_change_record(
        &change_name(),
        &test_key(),
        KeyVersion(2),
        vault_id(),
        &bytes,
        &limits(),
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.integrity.key_version");
}

#[test]
fn wrong_name_revision_fails_binding() {
    let bytes = encode_change_record(
        &change_name(),
        &base_change_record(),
        &test_key(),
        KeyVersion(1),
        &options(),
        &mut FixedSeedRng::new(6),
    )
    .unwrap();
    let wrong = ChangeRecordName::from_suffix(VaultRevision(3), [0; 4]);
    let error =
        decode_change_record(&wrong, &test_key(), KeyVersion(1), vault_id(), &bytes, &limits())
            .unwrap_err();
    assert_eq!(error.code(), "crypto.integrity.binding");
}

#[test]
fn wrong_vault_fails_binding() {
    let bytes = encode_change_record(
        &change_name(),
        &base_change_record(),
        &test_key(),
        KeyVersion(1),
        &options(),
        &mut FixedSeedRng::new(6),
    )
    .unwrap();
    let error = decode_change_record(
        &change_name(),
        &test_key(),
        KeyVersion(1),
        other_vault_id(),
        &bytes,
        &limits(),
    )
    .unwrap_err();
    assert_eq!(error.code(), "crypto.integrity.binding");
}

#[test]
fn payload_vault_id_mismatch_is_reported_after_binding() {
    let mut record = base_change_record();
    record.vault_id = other_vault_id();
    let bytes = seal_payload(&record, vault_id(), 2, KeyVersion(1), &test_key(), 6);
    let error = decode_change_record(
        &change_name(),
        &test_key(),
        KeyVersion(1),
        vault_id(),
        &bytes,
        &limits(),
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.integrity.vault_id");
}

#[test]
fn payload_revision_mismatch_is_reported_after_binding() {
    let mut record = base_change_record();
    record.revision = VaultRevision(3);
    let bytes = seal_payload(&record, vault_id(), 2, KeyVersion(1), &test_key(), 6);
    let error = decode_change_record(
        &change_name(),
        &test_key(),
        KeyVersion(1),
        vault_id(),
        &bytes,
        &limits(),
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.integrity.revision");
}

#[test]
fn a_snapshot_container_is_rejected_as_a_change_record() {
    let bytes = encode_snapshot(
        &SnapshotObjectName::new(VaultRevision(1)),
        &base_snapshot(),
        &test_key(),
        &options(),
        &mut FixedSeedRng::new(6),
    )
    .unwrap();
    let name = ChangeRecordName::from_suffix(VaultRevision(1), [0; 4]);
    let error =
        decode_change_record(&name, &test_key(), KeyVersion(1), vault_id(), &bytes, &limits())
            .unwrap_err();
    assert_eq!(error.code(), "vault.integrity.content_type");
}

#[test]
fn truncated_and_tampered_change_records_are_rejected() {
    let bytes = encode_change_record(
        &change_name(),
        &base_change_record(),
        &test_key(),
        KeyVersion(1),
        &options(),
        &mut FixedSeedRng::new(6),
    )
    .unwrap();
    let short = bytes.get(..65).unwrap();
    let error = decode_change_record(
        &change_name(),
        &test_key(),
        KeyVersion(1),
        vault_id(),
        short,
        &limits(),
    )
    .unwrap_err();
    assert_eq!(error.code(), "crypto.integrity.truncated");

    for position in 0..57 {
        let mut tampered = bytes.clone();
        let byte = tampered.get_mut(position).unwrap();
        *byte ^= 1;
        let error = decode_change_record(
            &change_name(),
            &test_key(),
            KeyVersion(1),
            vault_id(),
            &tampered,
            &limits(),
        )
        .unwrap_err();
        assert_eq!(error.stable_kind(), ErrorKind::Integrity, "header byte {position}");
    }
}

#[test]
fn decompression_limit_and_zero_limit_are_enforced() {
    let bytes = encode_change_record(
        &change_name(),
        &base_change_record(),
        &test_key(),
        KeyVersion(1),
        &options(),
        &mut FixedSeedRng::new(6),
    )
    .unwrap();
    let error = decode_change_record(
        &change_name(),
        &test_key(),
        KeyVersion(1),
        vault_id(),
        &bytes,
        &DecodeLimits::new(8),
    )
    .unwrap_err();
    assert_eq!(error.code(), "crypto.integrity.compression_bound");
    let error = decode_change_record(
        &change_name(),
        &test_key(),
        KeyVersion(1),
        vault_id(),
        &bytes,
        &DecodeLimits::new(0),
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.decode.limit");
}

#[test]
fn rng_failure_is_reported_while_encoding() {
    let error = encode_change_record(
        &change_name(),
        &base_change_record(),
        &test_key(),
        KeyVersion(1),
        &options(),
        &mut FailingRng,
    )
    .unwrap_err();
    assert_eq!(error.code(), "crypto.rng.entropy_unavailable");
}

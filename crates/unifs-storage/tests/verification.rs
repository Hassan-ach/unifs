#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{account_id, file_id, provider_time};
use unifs_provider_api::ObjectInfo;
use unifs_storage::{
    md5_hash, plan_download_ranges, validate_part_plans, validate_part_records,
    verify_part_metadata, verify_uploaded_part, PartIndex, PartPlan, PartRecord, PartStatus,
    ProviderHash,
};
use unifs_types::{CloudObjectName, ProviderChecksumAlg, ProviderObjectId};

fn record(offset: u64, length: u64) -> PartRecord {
    PartRecord {
        file_id: file_id("10000000-0000-0000-0000-000000000001"),
        part_index: PartIndex(0),
        byte_offset: offset,
        byte_length: length,
        account_id: account_id("00000000-0000-0000-0000-000000000001"),
        provider_object_id: ProviderObjectId::new("object-1".to_owned()).expect("object id"),
        cloud_object_name: CloudObjectName::from_bytes([1u8; 16]),
        provider_hash: Some(md5_hash(b"stored")),
        app_hash: Some(unifs_storage::AppHash { digest: vec![2u8; 32] }),
        provider_modified_at: provider_time("2026-01-01T00:00:00.000Z"),
        status: PartStatus::Verified,
    }
}

fn info(size: u64, checksum: Option<ProviderHash>, time: &str) -> ObjectInfo {
    ObjectInfo {
        provider_object_id: b"object-1".to_vec(),
        name: b"name".to_vec(),
        size,
        created_at: provider_time(time),
        modified_at: provider_time(time),
        checksum,
    }
}

fn hex_decode(text: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for index in (0..text.len()).step_by(2) {
        let pair = text.get(index..index + 2).expect("pair");
        bytes.push(u8::from_str_radix(pair, 16).expect("hex"));
    }
    bytes
}

#[test]
fn md5_matches_known_vectors() {
    let text = std::include_str!("fixtures/md5_vectors.txt");
    for line in text.lines().filter(|line| !line.is_empty()) {
        let (input, expected) = line.split_once(';').expect("separator");
        let bytes = if input == "empty" { Vec::new() } else { b"abc".to_vec() };
        let hash = md5_hash(&bytes);
        assert_eq!(hash.algorithm, ProviderChecksumAlg::Md5);
        assert_eq!(hash.digest, hex_decode(expected));
    }
}

#[test]
fn upload_verification_accepts_matching_size_and_checksum() {
    let expected = md5_hash(b"abc");
    let object = info(3, Some(expected.clone()), "2026-01-01T00:00:00.000Z");
    assert!(verify_uploaded_part(3, &expected, &object).is_ok());
}

#[test]
fn upload_verification_accepts_a_provider_without_a_checksum() {
    let expected = md5_hash(b"abc");
    let object = info(3, None, "2026-01-01T00:00:00.000Z");
    assert!(verify_uploaded_part(3, &expected, &object).is_ok());
}

#[test]
fn upload_verification_rejects_a_size_mismatch() {
    let expected = md5_hash(b"abc");
    let object = info(4, Some(expected.clone()), "2026-01-01T00:00:00.000Z");
    assert!(matches!(
        verify_uploaded_part(3, &expected, &object),
        Err(unifs_storage::Error::ProviderSizeMismatch { expected: 3, actual: 4 })
    ));
}

#[test]
fn upload_verification_rejects_a_checksum_mismatch() {
    let expected = md5_hash(b"abc");
    let other = md5_hash(b"abd");
    let object = info(3, Some(other), "2026-01-01T00:00:00.000Z");
    assert!(matches!(
        verify_uploaded_part(3, &expected, &object),
        Err(unifs_storage::Error::ChecksumMismatch)
    ));
}

#[test]
fn metadata_verification_accepts_matching_values() {
    let part = record(0, 6);
    let object = info(6, part.provider_hash.clone(), "2026-01-01T00:00:00.000Z");
    assert!(verify_part_metadata(&part, &object).is_ok());
}

#[test]
fn metadata_verification_rejects_size_checksum_and_time_mismatches() {
    let part = record(0, 6);
    assert!(matches!(
        verify_part_metadata(
            &part,
            &info(7, part.provider_hash.clone(), "2026-01-01T00:00:00.000Z")
        ),
        Err(unifs_storage::Error::ProviderSizeMismatch { .. })
    ));
    assert!(matches!(
        verify_part_metadata(&part, &info(6, None, "2026-01-01T00:00:00.000Z")),
        Err(unifs_storage::Error::ChecksumMismatch)
    ));
    assert!(matches!(
        verify_part_metadata(&part, &info(6, Some(md5_hash(b"other")), "2026-01-01T00:00:00.000Z")),
        Err(unifs_storage::Error::ChecksumMismatch)
    ));
    assert!(matches!(
        verify_part_metadata(
            &part,
            &info(6, part.provider_hash.clone(), "2026-01-02T00:00:00.000Z")
        ),
        Err(unifs_storage::Error::MetadataMismatch)
    ));
}

#[test]
fn metadata_verification_skips_the_checksum_when_the_record_has_none() {
    let mut part = record(0, 6);
    part.provider_hash = None;
    let object = info(6, Some(md5_hash(b"anything")), "2026-01-01T00:00:00.000Z");
    assert!(verify_part_metadata(&part, &object).is_ok());
}

#[test]
fn download_ranges_clip_each_part_and_skip_non_overlapping_parts() {
    let mut first = record(0, 10);
    first.part_index = PartIndex(0);
    let mut second = record(10, 20);
    second.part_index = PartIndex(1);
    let mut third = record(30, 70);
    third.part_index = PartIndex(2);
    let parts = vec![first, second, third];
    let ranges = plan_download_ranges(&parts, 5, 35).expect("ranges");
    assert_eq!(ranges.len(), 3);
    assert_eq!(ranges[0].part_index, 0);
    assert_eq!(ranges[0].range.start, 5);
    assert_eq!(ranges[0].range.max_len, 5);
    assert_eq!(ranges[1].part_index, 1);
    assert_eq!(ranges[1].range.start, 0);
    assert_eq!(ranges[1].range.max_len, 20);
    assert_eq!(ranges[2].part_index, 2);
    assert_eq!(ranges[2].range.start, 0);
    assert_eq!(ranges[2].range.max_len, 10);
}

#[test]
fn download_ranges_reject_a_range_past_the_stored_size() {
    let parts = vec![record(0, 10)];
    assert!(plan_download_ranges(&parts, 5, 10).is_err());
}

#[test]
fn part_layout_accepts_contiguous_parts_only() {
    let plan = vec![
        PartPlan {
            part_index: PartIndex(0),
            byte_offset: 0,
            byte_length: 10,
            account_id: account_id("00000000-0000-0000-0000-000000000001"),
        },
        PartPlan {
            part_index: PartIndex(1),
            byte_offset: 10,
            byte_length: 5,
            account_id: account_id("00000000-0000-0000-0000-000000000002"),
        },
    ];
    assert!(validate_part_plans(&plan, 15).is_ok());
    assert!(validate_part_plans(&plan, 16).is_err());
    let mut gap = plan.clone();
    gap[1].byte_offset = 11;
    assert!(validate_part_plans(&gap, 16).is_err());
    let mut zero = plan.clone();
    zero[1].byte_length = 0;
    assert!(validate_part_plans(&zero, 10).is_err());
}

#[test]
fn part_records_follow_the_same_layout_rule() {
    let parts = vec![record(0, 10), record(10, 5)];
    assert!(validate_part_records(&parts, 15).is_ok());
    assert!(validate_part_records(&parts, 14).is_err());
    assert!(validate_part_records(&[], 0).is_ok());
    assert!(validate_part_records(&[], 1).is_err());
}

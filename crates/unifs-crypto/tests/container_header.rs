#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod fixtures;

use unifs_crypto::{ContainerContentType, ContainerHeader, Error};
use unifs_support::test_util::FixedSeedRng;
use unifs_types::{BindingId, KeyVersion};

const BINDING: [u8; 16] = [0xAB; 16];
const SEGMENT: u32 = 1024;

fn header() -> ContainerHeader {
    ContainerHeader::new(
        ContainerContentType::File,
        KeyVersion(1),
        SEGMENT,
        BindingId::from_bytes(BINDING),
        0,
        &mut FixedSeedRng::new(3),
    )
    .unwrap()
}

#[test]
fn a_header_encodes_to_the_fixed_57_byte_layout() {
    let encoded = header().encode();
    assert_eq!(encoded.len(), 57);
    assert_eq!(&encoded[..4], b"UNFC");
    assert_eq!(encoded[4], 1);
    assert_eq!(encoded[5], 1);
    assert_eq!(&encoded[6..10], &1u32.to_be_bytes());
    assert_eq!(&encoded[10..14], &SEGMENT.to_be_bytes());
    assert_eq!(&encoded[14..30], &BINDING);
    assert_eq!(&encoded[30..38], &0u64.to_be_bytes());
}

#[test]
fn a_header_round_trips_through_its_bytes() {
    let original = header();
    let decoded = ContainerHeader::decode(&original.encode()).unwrap();
    assert_eq!(decoded.content_type(), ContainerContentType::File);
    assert_eq!(decoded.key_version(), KeyVersion(1));
    assert_eq!(decoded.segment_size(), SEGMENT);
    assert_eq!(decoded.binding_id(), &BindingId::from_bytes(BINDING));
    assert_eq!(decoded.binding_number(), 0);
    assert_eq!(decoded.nonce_prefix(), original.nonce_prefix());
}

#[test]
fn decode_accepts_trailing_object_bytes() {
    let mut object = header().encode().to_vec();
    object.extend_from_slice(b"segment bytes");
    let decoded = ContainerHeader::decode(&object).unwrap();
    assert_eq!(decoded.segment_size(), SEGMENT);
}

#[test]
fn every_content_type_round_trips() {
    for (value, content_type) in [
        (1u8, ContainerContentType::File),
        (2, ContainerContentType::Snapshot),
        (3, ContainerContentType::ChangeRecord),
    ] {
        let mut bytes = header().encode();
        bytes[5] = value;
        assert_eq!(ContainerHeader::decode(&bytes).unwrap().content_type(), content_type);
        assert_eq!(content_type.as_u8(), value);
    }
}

#[test]
fn each_truncation_length_is_rejected() {
    let encoded = header().encode();
    for length in 0..57 {
        assert_eq!(
            ContainerHeader::decode(&encoded[..length]).unwrap_err(),
            Error::Truncated,
            "length {length}"
        );
    }
}

#[test]
fn magic_version_content_type_and_key_version_are_validated() {
    let encoded = header().encode();

    let mut bad_magic = encoded;
    bad_magic[0] = b'X';
    assert_eq!(ContainerHeader::decode(&bad_magic).unwrap_err(), Error::Magic);

    let mut bad_version = encoded;
    bad_version[4] = 2;
    assert_eq!(ContainerHeader::decode(&bad_version).unwrap_err(), Error::FormatVersion);

    for content_type in [0u8, 4, 255] {
        let mut bad_type = encoded;
        bad_type[5] = content_type;
        assert_eq!(
            ContainerHeader::decode(&bad_type).unwrap_err(),
            Error::ContentType,
            "content type {content_type}"
        );
    }

    let mut zero_key = encoded;
    zero_key[6..10].copy_from_slice(&0u32.to_be_bytes());
    assert_eq!(ContainerHeader::decode(&zero_key).unwrap_err(), Error::KeyVersion);
}

#[test]
fn segment_size_bounds_are_enforced_on_decode_and_construction() {
    let encoded = header().encode();
    for size in [0u32, 16_777_217, u32::MAX] {
        let mut bad = encoded;
        bad[10..14].copy_from_slice(&size.to_be_bytes());
        assert_eq!(ContainerHeader::decode(&bad).unwrap_err(), Error::SegmentSize, "size {size}");
        assert_eq!(
            ContainerHeader::new(
                ContainerContentType::File,
                KeyVersion(1),
                size,
                BindingId::from_bytes(BINDING),
                0,
                &mut FixedSeedRng::new(1),
            )
            .unwrap_err(),
            Error::SegmentSize,
            "construction size {size}"
        );
    }
    for size in [1u32, 16_777_216] {
        assert!(ContainerHeader::new(
            ContainerContentType::File,
            KeyVersion(1),
            size,
            BindingId::from_bytes(BINDING),
            0,
            &mut FixedSeedRng::new(1),
        )
        .is_ok());
    }
}

#[test]
fn binding_verification_compares_all_three_components() {
    let header = header();
    assert!(header
        .verify_binding(ContainerContentType::File, BindingId::from_bytes(BINDING), 0,)
        .is_ok());
    assert_eq!(
        header
            .verify_binding(ContainerContentType::Snapshot, BindingId::from_bytes(BINDING), 0,)
            .unwrap_err(),
        Error::Binding
    );
    assert_eq!(
        header
            .verify_binding(ContainerContentType::File, BindingId::from_bytes([0xCD; 16]), 0,)
            .unwrap_err(),
        Error::Binding
    );
    assert_eq!(
        header
            .verify_binding(ContainerContentType::File, BindingId::from_bytes(BINDING), 1,)
            .unwrap_err(),
        Error::Binding
    );
}

#[test]
fn the_nonce_prefix_is_drawn_from_the_injected_rng() {
    let first = ContainerHeader::new(
        ContainerContentType::File,
        KeyVersion(1),
        SEGMENT,
        BindingId::from_bytes(BINDING),
        0,
        &mut FixedSeedRng::new(4),
    )
    .unwrap();
    let second = ContainerHeader::new(
        ContainerContentType::File,
        KeyVersion(1),
        SEGMENT,
        BindingId::from_bytes(BINDING),
        0,
        &mut FixedSeedRng::new(4),
    )
    .unwrap();
    let other = ContainerHeader::new(
        ContainerContentType::File,
        KeyVersion(1),
        SEGMENT,
        BindingId::from_bytes(BINDING),
        0,
        &mut FixedSeedRng::new(5),
    )
    .unwrap();
    assert_eq!(first.nonce_prefix(), second.nonce_prefix());
    assert_ne!(first.nonce_prefix(), other.nonce_prefix());
}

#[test]
fn the_pinned_header_matches_the_format_golden() {
    let golden = fixtures::hex(&fixtures::value("container_header_golden.hex", "header"));
    assert_eq!(header().encode().to_vec(), golden);
}

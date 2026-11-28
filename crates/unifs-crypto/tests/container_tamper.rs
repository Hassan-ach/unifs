#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use unifs_crypto::{
    decrypt_container, decrypt_segment, encrypt_container, read_plaintext_range,
    read_plaintext_range_stored, segment_count, segment_plaintext_len, segments_covering,
    stored_range_for_segments, ContainerContentType, ContainerHeader, Error, SecretKey,
    CONTAINER_HEADER_LEN,
};
use unifs_support::test_util::FixedSeedRng;
use unifs_types::{BindingId, KeyVersion};

const SEGMENT: u32 = 8;

fn key() -> SecretKey {
    SecretKey::from_bytes([0x31; 32])
}

fn header() -> ContainerHeader {
    ContainerHeader::new(
        ContainerContentType::File,
        KeyVersion(2),
        SEGMENT,
        BindingId::from_bytes([0x42; 16]),
        11,
        &mut FixedSeedRng::new(21),
    )
    .unwrap()
}

fn plaintext(length: usize) -> Vec<u8> {
    (0..length).map(|index| (index % 251) as u8).collect()
}

fn sealed(length: usize) -> (ContainerHeader, Vec<u8>) {
    let header = header();
    let object = encrypt_container(&key(), &header, &plaintext(length)).unwrap();
    (header, object)
}

fn segment_offsets(length: usize) -> Vec<(usize, usize)> {
    let mut offsets = Vec::new();
    let mut position = CONTAINER_HEADER_LEN;
    for index in 0..segment_count(length as u64, SEGMENT).unwrap() {
        let plain = segment_plaintext_len(length as u64, index, SEGMENT).unwrap() as usize;
        offsets.push((position, plain + 16));
        position += plain + 16;
    }
    offsets
}

#[test]
fn every_segment_position_is_authenticated() {
    let length = 21;
    let (_, object) = sealed(length);
    for (offset, size) in segment_offsets(length) {
        for position in [offset, offset + size / 2, offset + size - 1] {
            let mut crafted = object.clone();
            crafted[position] ^= 0x80;
            assert_eq!(
                decrypt_container(&key(), &crafted).unwrap_err(),
                Error::Aead,
                "position {position}"
            );
        }
    }
}

#[test]
fn removing_the_final_segment_is_detected() {
    let length = 21;
    let (_, object) = sealed(length);
    let last = *segment_offsets(length).last().unwrap();
    let truncated = &object[..last.0];
    assert_eq!(decrypt_container(&key(), truncated).unwrap_err(), Error::Aead);
}

#[test]
fn truncating_inside_the_final_tag_is_detected() {
    let (_, object) = sealed(21);
    assert_eq!(decrypt_container(&key(), &object[..object.len() - 1]).unwrap_err(), Error::Aead);
}

#[test]
fn appending_bytes_after_the_final_segment_is_detected() {
    let (_, mut object) = sealed(21);
    object.push(0);
    assert_eq!(decrypt_container(&key(), &object).unwrap_err(), Error::Aead);
    object.extend_from_slice(&[0u8; 8]);
    assert_eq!(decrypt_container(&key(), &object).unwrap_err(), Error::Aead);
}

#[test]
fn swapping_two_segments_is_detected_by_the_counter() {
    let length = 40;
    let (_, mut object) = sealed(length);
    let offsets = segment_offsets(length);
    let first = offsets[0];
    let second = offsets[1];
    let first_bytes: Vec<u8> = object[first.0..first.0 + first.1].to_vec();
    let second_bytes: Vec<u8> = object[second.0..second.0 + second.1].to_vec();
    object[first.0..first.0 + first.1].copy_from_slice(&second_bytes);
    object[second.0..second.0 + second.1].copy_from_slice(&first_bytes);
    assert_eq!(decrypt_container(&key(), &object).unwrap_err(), Error::Aead);
}

#[test]
fn the_last_flag_is_part_of_the_segment_authentication() {
    let (header, object) = sealed(21);
    let offsets = segment_offsets(21);
    let first = offsets[0];
    let segment = &object[first.0..first.0 + first.1];
    assert_eq!(decrypt_segment(&key(), &header, 0, true, segment).unwrap_err(), Error::Aead);
    let middle = offsets[1];
    let segment = &object[middle.0..middle.0 + middle.1];
    assert!(decrypt_segment(&key(), &header, 1, false, segment).is_ok());
    let final_offset = *offsets.last().unwrap();
    let segment = &object[final_offset.0..final_offset.0 + final_offset.1];
    let error = decrypt_segment(&key(), &header, 2, false, segment).unwrap_err();
    assert!(matches!(error, Error::Aead | Error::SegmentLength));
}

#[test]
fn a_changed_binding_or_segment_size_breaks_authentication() {
    let (_, object) = sealed(40);
    let mut changed_binding = object.clone();
    changed_binding[30..38].copy_from_slice(&12u64.to_be_bytes());
    assert_eq!(decrypt_container(&key(), &changed_binding).unwrap_err(), Error::Aead);
    let mut changed_segment = object;
    changed_segment[10..14].copy_from_slice(&9u32.to_be_bytes());
    assert_eq!(decrypt_container(&key(), &changed_segment).unwrap_err(), Error::Aead);
}

#[test]
fn binding_verification_catches_a_whole_object_swap() {
    let (header, _) = sealed(8);
    assert_eq!(
        header
            .verify_binding(ContainerContentType::File, BindingId::from_bytes([0x42; 16]), 12,)
            .unwrap_err(),
        Error::Binding
    );
}

#[test]
fn partial_ranges_match_the_corresponding_plaintext_slice() {
    let length = 100;
    let (header, object) = sealed(length);
    let full = plaintext(length);
    let ranges = [
        (0usize, 1usize),
        (0, 8),
        (7, 2),
        (8, 1),
        (8, 8),
        (9, 30),
        (95, 5),
        (99, 1),
        (40, 0),
        (100, 0),
    ];
    for (start, count) in ranges {
        let read = read_plaintext_range(
            &key(),
            &header,
            length as u64,
            &object,
            start as u64,
            count as u64,
        )
        .unwrap();
        assert_eq!(read, &full[start..start + count], "range {start}+{count}");
    }
}

#[test]
fn a_stored_range_slice_reads_the_same_plaintext() {
    let length = 100;
    let (header, object) = sealed(length);
    for (start, count) in [(0, 1), (7, 2), (9, 30), (95, 5)] {
        let (first, last) =
            segments_covering(start, count, length as u64, SEGMENT).unwrap().unwrap();
        let (offset, region_len) =
            stored_range_for_segments(first, last, length as u64, SEGMENT).unwrap();
        let offset = usize::try_from(offset).unwrap();
        let region_len = usize::try_from(region_len).unwrap();
        let slice = &object[offset..offset + region_len];
        let read = read_plaintext_range_stored(
            &key(),
            &header,
            length as u64,
            u64::try_from(offset).unwrap(),
            slice,
            start,
            count,
        )
        .unwrap();
        let begin = usize::try_from(start).unwrap();
        let finish = usize::try_from(start + count).unwrap();
        assert_eq!(read, &plaintext(length)[begin..finish], "range {start}+{count}");
    }
}

#[test]
fn a_stored_range_slice_that_is_too_short_is_rejected() {
    let length = 100;
    let (header, object) = sealed(length);
    let (first, last) = segments_covering(9, 30, length as u64, SEGMENT).unwrap().unwrap();
    let (offset, region_len) =
        stored_range_for_segments(first, last, length as u64, SEGMENT).unwrap();
    let offset = usize::try_from(offset).unwrap();
    let region_len = usize::try_from(region_len).unwrap();
    let slice = &object[offset..offset + region_len - 1];
    assert_eq!(
        read_plaintext_range_stored(
            &key(),
            &header,
            length as u64,
            u64::try_from(offset).unwrap(),
            slice,
            9,
            30,
        )
        .unwrap_err(),
        Error::Truncated
    );
}

#[test]
fn a_partial_read_outside_the_plaintext_is_rejected() {
    let length = 20;
    let (header, object) = sealed(length);
    assert_eq!(
        read_plaintext_range(&key(), &header, length as u64, &object, 21, 0).unwrap_err(),
        Error::SegmentOrder
    );
    assert_eq!(
        read_plaintext_range(&key(), &header, length as u64, &object, 19, 2).unwrap_err(),
        Error::SegmentOrder
    );
    assert_eq!(
        read_plaintext_range(&key(), &header, length as u64, &object, 0, 21).unwrap_err(),
        Error::SegmentOrder
    );
}

#[test]
fn a_partial_read_verifies_only_the_covering_segments() {
    let length = 40;
    let (header, object) = sealed(length);
    let offsets = segment_offsets(length);
    let last = *offsets.last().unwrap();
    let mut damaged = object;
    damaged[last.0] ^= 0x01;
    let read = read_plaintext_range(&key(), &header, length as u64, &damaged, 0, 4).unwrap();
    assert_eq!(read, &plaintext(length)[..4]);
    assert_eq!(
        read_plaintext_range(&key(), &header, length as u64, &damaged, 32, 1).unwrap_err(),
        Error::Aead
    );
}

#[test]
fn a_partial_read_requires_the_matching_header() {
    let length = 20;
    let (header, object) = sealed(length);
    let other = ContainerHeader::new(
        ContainerContentType::File,
        KeyVersion(2),
        SEGMENT,
        BindingId::from_bytes([0x42; 16]),
        12,
        &mut FixedSeedRng::new(21),
    )
    .unwrap();
    assert_eq!(
        read_plaintext_range(&key(), &other, length as u64, &object, 0, 1).unwrap_err(),
        Error::Binding
    );
    assert_eq!(
        read_plaintext_range(&key(), &header, length as u64, &object[..object.len() - 1], 0, 1)
            .unwrap_err(),
        Error::SegmentOrder
    );
}

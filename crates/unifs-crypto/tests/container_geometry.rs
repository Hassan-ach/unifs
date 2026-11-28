#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use unifs_crypto::{
    container_stored_size, segment_count, segment_plaintext_len, segments_covering,
    stored_range_for_segments, Error,
};

#[test]
fn segment_count_rounds_up_and_is_never_zero() {
    let size = 1024;
    for (plaintext, expected) in
        [(0u64, 1u64), (1, 1), (1023, 1), (1024, 1), (1025, 2), (2048, 2), (2049, 3)]
    {
        assert_eq!(segment_count(plaintext, size).unwrap(), expected, "{plaintext}");
    }
}

#[test]
fn stored_size_adds_the_header_and_one_tag_per_segment() {
    assert_eq!(container_stored_size(0, 1024).unwrap(), 57 + 16);
    assert_eq!(container_stored_size(1024, 1024).unwrap(), 57 + 1024 + 16);
    assert_eq!(container_stored_size(1025, 1024).unwrap(), 57 + 1025 + 32);
    assert_eq!(container_stored_size(2048, 1024).unwrap(), 57 + 2048 + 32);
    assert_eq!(container_stored_size(2049, 1024).unwrap(), 57 + 2049 + 48);
}

#[test]
fn segment_plaintext_lengths_expose_the_final_partial_segment() {
    assert_eq!(segment_plaintext_len(0, 0, 1024).unwrap(), 0);
    assert_eq!(segment_plaintext_len(1024, 0, 1024).unwrap(), 1024);
    assert_eq!(segment_plaintext_len(1025, 0, 1024).unwrap(), 1024);
    assert_eq!(segment_plaintext_len(1025, 1, 1024).unwrap(), 1);
    assert_eq!(segment_plaintext_len(2048, 1, 1024).unwrap(), 1024);
    assert_eq!(segment_plaintext_len(1025, 2, 1024).unwrap_err(), Error::SegmentOrder);
    assert_eq!(segment_plaintext_len(0, 1, 1024).unwrap_err(), Error::SegmentOrder);
}

#[test]
fn covering_segments_include_every_byte_of_the_requested_range() {
    assert_eq!(segments_covering(0, 0, 4096, 1024).unwrap(), None);
    assert_eq!(segments_covering(0, 1, 4096, 1024).unwrap(), Some((0, 0)));
    assert_eq!(segments_covering(1023, 2, 4096, 1024).unwrap(), Some((0, 1)));
    assert_eq!(segments_covering(1024, 1, 4096, 1024).unwrap(), Some((1, 1)));
    assert_eq!(segments_covering(1024, 1024, 4096, 1024).unwrap(), Some((1, 1)));
    assert_eq!(segments_covering(1024, 1025, 4096, 1024).unwrap(), Some((1, 2)));
    assert_eq!(segments_covering(4095, 1, 4096, 1024).unwrap(), Some((3, 3)));
    assert_eq!(segments_covering(4096, 1, 4096, 1024).unwrap_err(), Error::SegmentOrder);
    assert_eq!(segments_covering(u64::MAX, 1, u64::MAX, 1024).unwrap_err(), Error::SegmentOrder);
}

#[test]
fn stored_ranges_use_the_fixed_stride_and_include_the_final_tag() {
    assert_eq!(stored_range_for_segments(0, 0, 1024, 1024).unwrap(), (57, 1024 + 16));
    assert_eq!(stored_range_for_segments(0, 1, 1025, 1024).unwrap(), (57, 1024 + 16 + 1 + 16));
    assert_eq!(stored_range_for_segments(1, 1, 2049, 1024).unwrap(), (57 + 1024 + 16, 1024 + 16));
    assert_eq!(
        stored_range_for_segments(2, 2, 2049, 1024).unwrap(),
        (57 + 2 * (1024 + 16), 1 + 16)
    );
    assert_eq!(stored_range_for_segments(1, 0, 2049, 1024).unwrap_err(), Error::SegmentOrder);
    assert_eq!(
        stored_range_for_segments(0, 2, 2049, 1024).unwrap(),
        (57, 2 * (1024 + 16) + 1 + 16)
    );
    assert_eq!(stored_range_for_segments(0, 3, 2049, 1024).unwrap_err(), Error::SegmentOrder);
}

#[test]
fn geometry_rejects_unrepresentable_sizes() {
    assert_eq!(container_stored_size(u64::MAX, 1).unwrap_err(), Error::ContainerTooLarge);
    assert_eq!(segment_count(0, 0).unwrap_err(), Error::SegmentSize);
    assert_eq!(segment_count(0, 16_777_217).unwrap_err(), Error::SegmentSize);
}

//! specs/unifs-provider-api.md §11 micro-feature 7: confirmed offset.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use unifs_provider_api::{confirmed_offset_accepted, Error};

#[test]
fn confirmed_offset_accepts_zero_aligned_middle_and_total() {
    for (alignment, total, offset) in
        [(16u64, 100u64, 0u64), (16, 100, 64), (16, 100, 100), (16, 0, 0)]
    {
        assert_eq!(
            confirmed_offset_accepted(alignment, total, offset),
            Ok(()),
            "specs/unifs-provider-api.md §6.2 checks 3 and 4"
        );
    }
}

#[test]
fn confirmed_offset_rejects_unaligned_and_past_end_with_first_failure_order() {
    let unaligned = confirmed_offset_accepted(16, 100, 8).unwrap_err();
    assert_eq!(unaligned, Error::confirmed_offset("unaligned", 16, 100, 8));
    assert_eq!(unaligned.code(), "provider.upload.confirmed_offset");
    assert_eq!(unaligned.detail(), "unaligned");
    let context = unaligned.context();
    assert_eq!(context.alignment(), Some(16));
    assert_eq!(context.total_size(), Some(100));
    assert_eq!(context.offset(), Some(8));

    let past_end = confirmed_offset_accepted(16, 100, 101).unwrap_err();
    assert_eq!(past_end, Error::confirmed_offset("past_end", 16, 100, 101));

    let alignment = confirmed_offset_accepted(0, 100, 101).unwrap_err();
    assert_eq!(alignment, Error::capabilities_alignment());
}

#[test]
fn zero_length_object_accepts_only_zero() {
    assert_eq!(confirmed_offset_accepted(16, 0, 0), Ok(()));
    assert_eq!(
        confirmed_offset_accepted(16, 0, 1),
        Err(Error::confirmed_offset("past_end", 16, 0, 1))
    );
}

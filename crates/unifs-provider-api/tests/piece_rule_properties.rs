//! specs/unifs-provider-api.md §11 micro-feature 6: piece-rule properties.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use proptest::prelude::*;
use unifs_provider_api::{piece_accepted, Error};

enum Expected {
    Accepted,
    Alignment,
    PieceRule(&'static str),
}

fn expected_outcome(alignment: u64, total_size: u64, offset: u64, piece_length: u64) -> Expected {
    if alignment == 0 {
        return Expected::Alignment;
    }
    if piece_length == 0 {
        return Expected::PieceRule("empty_piece");
    }
    let Some(end) = offset.checked_add(piece_length) else {
        return Expected::PieceRule("overflow");
    };
    if end > total_size {
        return Expected::PieceRule("past_end");
    }
    if end < total_size && !piece_length.is_multiple_of(alignment) {
        return Expected::PieceRule("misaligned");
    }
    Expected::Accepted
}

proptest! {
    #[test]
    fn accepted_pieces_satisfy_the_section_6_1_invariants(
        alignment in 1u64..=64,
        total_size in 1u64..=4096,
        offset in 0u64..=4096,
        piece_length in 0u64..=1024,
    ) {
        let end = offset.saturating_add(piece_length);
        match piece_accepted(alignment, total_size, offset, piece_length) {
            Ok(()) => {
                prop_assert!(piece_length > 0, "spec §6.1 check 2");
                prop_assert!(end <= total_size, "spec §6.1 check 4");
                prop_assert!(
                    end == total_size || piece_length.is_multiple_of(alignment),
                    "spec §6.1 check 5"
                );
            }
            Err(error) => {
                prop_assert_eq!(error.code(), "provider.upload.piece_rule");
                prop_assert!(matches!(
                    error.detail(),
                    "empty_piece" | "overflow" | "past_end" | "misaligned"
                ));
                let context = error.context();
                prop_assert_eq!(context.alignment(), Some(alignment));
                prop_assert_eq!(context.total_size(), Some(total_size));
                prop_assert_eq!(context.offset(), Some(offset));
                prop_assert_eq!(context.piece_length(), Some(piece_length));
            }
        }
    }

    #[test]
    fn rejection_detail_matches_the_first_failing_check(
        alignment in 0u64..=4,
        total_size in 0u64..=128,
        offset in 0u64..=128,
        piece_length in 0u64..=128,
    ) {
        let result = piece_accepted(alignment, total_size, offset, piece_length);
        match expected_outcome(alignment, total_size, offset, piece_length) {
            Expected::Accepted => prop_assert!(result.is_ok(), "spec §6.1 check 6"),
            Expected::Alignment => {
                prop_assert_eq!(result.unwrap_err(), Error::capabilities_alignment());
            }
            Expected::PieceRule(detail) => {
                let error = result.unwrap_err();
                prop_assert_eq!(error.code(), "provider.upload.piece_rule");
                prop_assert_eq!(error.detail(), detail);
            }
        }
    }

    #[test]
    fn overflow_is_reported_before_the_total_size_check(
        offset in u64::MAX - 8..=u64::MAX,
        piece_length in 1u64..=8,
        total_size in any::<u64>(),
    ) {
        prop_assume!(offset.checked_add(piece_length).is_none());
        let error = piece_accepted(1, total_size, offset, piece_length).unwrap_err();
        prop_assert_eq!(error.detail(), "overflow", "spec §6.1 check 3");
    }
}

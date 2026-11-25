//! specs/unifs-provider-api.md §11 micro-feature 5: piece rule.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use unifs_provider_api::{piece_accepted, Error};

const FIXTURE: &str = include_str!("fixtures/piece_rule.txt");

fn expected_error(
    detail: &'static str,
    alignment: u64,
    total: u64,
    offset: u64,
    piece: u64,
) -> Error {
    match detail {
        "alignment" => Error::capabilities_alignment(),
        other => Error::piece_rule(other, alignment, total, offset, piece),
    }
}

#[test]
fn piece_rule_matches_every_known_answer_row() {
    // specs/unifs-provider-api.md §6.1 and fixtures/piece_rule.txt.
    let mut rows = 0;
    for line in FIXTURE.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split('|').collect();
        let alignment = parts[0].parse().unwrap();
        let total = parts[1].parse().unwrap();
        let offset = parts[2].parse().unwrap();
        let piece = parts[3].parse().unwrap();
        let result = piece_accepted(alignment, total, offset, piece);

        if parts[4] == "accepted" {
            assert!(result.is_ok(), "fixture row: {line}, spec §6.1");
        } else {
            let error = result.unwrap_err();
            let expected = expected_error(parts[5], alignment, total, offset, piece);
            assert_eq!(error, expected, "fixture row: {line}, spec §6.1");
        }
        rows += 1;
    }
    assert_eq!(rows, 8, "fixture must cover every section 6.1 rule");
}

#[test]
fn piece_rule_error_carries_only_safe_numbers_and_its_detail() {
    let error = piece_accepted(16, 100, 0, 8).unwrap_err();
    assert_eq!(error.code(), "provider.upload.piece_rule");
    assert_eq!(error.detail(), "misaligned");
    let context = error.context();
    assert_eq!(context.alignment(), Some(16));
    assert_eq!(context.total_size(), Some(100));
    assert_eq!(context.offset(), Some(0));
    assert_eq!(context.piece_length(), Some(8));
}

#[test]
fn alignment_failure_wins_before_piece_and_range_failures() {
    let error = piece_accepted(0, 0, 0, 0).unwrap_err();
    assert_eq!(error, Error::capabilities_alignment());
}

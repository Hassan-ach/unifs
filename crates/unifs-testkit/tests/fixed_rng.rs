#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §4.2, §5.2, §6.1: the fixed RNG is support's `test-util` type and its known
//! answers are support's `fixed_seed.txt` lines; this crate adds no second vector file.

use unifs_support::Rng;
use unifs_testkit::build_fixed_rng;

struct FixedSeed {
    seed: u64,
    bytes16: Vec<u8>,
    u64_1: u64,
    u64_2: u64,
}

/// Parses support's fixture: `seed n`, `bytes16 hex`, `u64_1 n`, `u64_2 n`.
fn fixture() -> FixedSeed {
    let text = std::include_str!("../../unifs-support/tests/fixtures/fixed_seed.txt");
    let mut seed = None;
    let mut bytes16 = None;
    let mut u64_1 = None;
    let mut u64_2 = None;
    for line in text.lines().filter(|line| !line.starts_with('#')) {
        let Some((key, value)) = line.split_once(' ') else { continue };
        match key {
            "seed" => seed = Some(value.parse().expect("seed parses")),
            "bytes16" => bytes16 = Some(hex_decode(value)),
            "u64_1" => u64_1 = Some(value.parse().expect("u64_1 parses")),
            "u64_2" => u64_2 = Some(value.parse().expect("u64_2 parses")),
            _ => {}
        }
    }
    FixedSeed {
        seed: seed.expect("seed line"),
        bytes16: bytes16.expect("bytes16 line"),
        u64_1: u64_1.expect("u64_1 line"),
        u64_2: u64_2.expect("u64_2 line"),
    }
}

fn hex_decode(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&text[index..index + 2], 16).expect("hex byte"))
        .collect()
}

#[test]
fn bytes_and_words_match_supports_fixture() {
    let known = fixture();
    // One stream, seen three ways: a sixteen-byte fill, word reads, and the
    // partial-word split (spec §5.2).
    let mut rng = build_fixed_rng(known.seed);
    let mut bytes = vec![0u8; 16];
    rng.fill_bytes(&mut bytes).expect("fixed fill succeeds");
    assert_eq!(bytes, known.bytes16, "sixteen bytes are the fixture line");

    let mut rng = build_fixed_rng(known.seed);
    assert_eq!(rng.next_u64().expect("next_u64 succeeds"), known.u64_1);
    assert_eq!(rng.next_u64().expect("next_u64 succeeds"), known.u64_2);
    assert_eq!(known.u64_1.to_be_bytes(), known.bytes16[0..8], "u64_1 is the stream's first word");
    assert_eq!(
        known.u64_2.to_be_bytes(),
        known.bytes16[8..16],
        "u64_2 is the stream's second word"
    );
}

#[test]
fn zero_length_fill_does_not_change_the_next_word() {
    let known = fixture();
    let mut rng = build_fixed_rng(known.seed);

    rng.fill_bytes(&mut []).expect("a zero-length fill succeeds");
    assert_eq!(rng.next_u64().expect("next_u64 succeeds"), known.u64_1, "state did not step");
}

#[test]
fn partial_word_fill_consumes_the_whole_word() {
    let known = fixture();
    let mut rng = build_fixed_rng(known.seed);

    let mut one = [0u8; 1];
    rng.fill_bytes(&mut one).expect("fixed fill succeeds");
    assert_eq!(one, &known.bytes16[..1], "a one-byte fill yields the first fixture byte");

    let mut eight = [0u8; 8];
    rng.fill_bytes(&mut eight).expect("fixed fill succeeds");
    assert_eq!(
        eight,
        known.bytes16[8..16],
        "the partial fill consumed the first word; the next fill is the second word"
    );
}

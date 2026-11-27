#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use unifs_crypto::{Error, RecoveryKey};
use unifs_support::test_util::{FailingRng, FixedSeedRng};

const SECRET: [u8; 32] = [
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f,
    0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f,
];

fn valid_text() -> String {
    RecoveryKey::from_secret_bytes(SECRET).encode()
}

#[test]
fn recovery_key_text_round_trips_through_the_payload() {
    let key = RecoveryKey::from_secret_bytes(SECRET);
    let text = key.encode();
    assert_eq!(text.len(), 69);
    assert_eq!(text.matches('-').count(), 13);
    assert_eq!(text.replace('-', "").len(), 56);
    let parsed = RecoveryKey::parse(&text).unwrap();
    assert!(parsed.ct_eq(&key));
    assert_eq!(parsed.expose_payload(), key.expose_payload());
}

#[test]
fn text_parsing_ignores_case_dashes_and_whitespace() {
    let key = RecoveryKey::from_secret_bytes(SECRET);
    let text = key.encode();
    let noisy = format!(" \n{}\t ", text.replace('-', " ").to_lowercase());
    let parsed = RecoveryKey::parse(&noisy).unwrap();
    assert!(parsed.ct_eq(&key));
}

#[test]
fn text_parsing_accepts_the_zero_and_one_aliases() {
    let key = RecoveryKey::from_secret_bytes(SECRET);
    let canonical = key.encode().replace('-', "");
    let aliased = canonical.replace('0', "O").replace('1', "I");
    let parsed = RecoveryKey::parse(&aliased).unwrap();
    assert!(parsed.ct_eq(&key));
    let aliased_l = canonical.replace('1', "L");
    let parsed_l = RecoveryKey::parse(&aliased_l).unwrap();
    assert!(parsed_l.ct_eq(&key));
}

#[test]
fn a_wrong_length_is_rejected_before_checksum_work() {
    let text = valid_text();
    assert_eq!(
        RecoveryKey::parse(&text[..text.len() - 1]).unwrap_err(),
        Error::RecoveryInvalidLength
    );
    assert_eq!(RecoveryKey::parse(&format!("{text}0")).unwrap_err(), Error::RecoveryInvalidLength);
    assert_eq!(RecoveryKey::parse("").unwrap_err(), Error::RecoveryInvalidLength);
}

#[test]
fn a_symbol_outside_the_alphabet_is_rejected() {
    let mut symbols: Vec<char> = valid_text().chars().filter(|c| *c != '-').collect();
    symbols[5] = 'U';
    let text: String = symbols.into_iter().collect();
    assert_eq!(RecoveryKey::parse(&text).unwrap_err(), Error::RecoveryInvalidChar);
}

#[test]
fn a_single_symbol_typo_is_caught_by_the_checksum() {
    let canonical = valid_text().replace('-', "");
    for position in [0usize, 7, 28, 55] {
        let mut symbols: Vec<char> = canonical.chars().collect();
        let original = symbols[position];
        let replacement = if original == '7' { '8' } else { '7' };
        symbols[position] = replacement;
        let text: String = symbols.into_iter().collect();
        let error = RecoveryKey::parse(&text).unwrap_err();
        assert!(
            error == Error::RecoveryChecksum || error == Error::RecoveryVersion,
            "position {position} produced {error:?}"
        );
    }
}

#[test]
fn a_corrupted_payload_fails_checksum_validation() {
    let key = RecoveryKey::from_secret_bytes(SECRET);
    let mut payload = *key.expose_payload();
    payload[10] ^= 0x80;
    assert_eq!(RecoveryKey::from_payload(payload).unwrap_err(), Error::RecoveryChecksum);
}

#[test]
fn an_unsupported_payload_version_is_rejected() {
    let mut payload = [0u8; 35];
    payload[0] = 2;
    payload[1..33].copy_from_slice(&SECRET);
    let prefix: &[u8; 33] = payload[..33].try_into().unwrap();
    let checksum = unifs_crypto::recovery_checksum(prefix);
    payload[33..].copy_from_slice(&checksum);
    assert_eq!(RecoveryKey::from_payload(payload).unwrap_err(), Error::RecoveryVersion);
}

#[test]
fn generation_is_deterministic_for_a_fixed_seed_and_uses_32_random_bytes() {
    let first = RecoveryKey::generate(&mut FixedSeedRng::new(11)).unwrap();
    let second = RecoveryKey::generate(&mut FixedSeedRng::new(11)).unwrap();
    let other = RecoveryKey::generate(&mut FixedSeedRng::new(12)).unwrap();
    assert!(first.ct_eq(&second));
    assert!(!first.ct_eq(&other));
    assert_eq!(first.expose_payload()[0], 1);
    assert!(RecoveryKey::generate(&mut FailingRng)
        .unwrap_err()
        .code()
        .ends_with("entropy_unavailable"));
}

#[test]
fn recovery_key_debug_redacts_payload_and_text() {
    let key = RecoveryKey::from_secret_bytes(SECRET);
    let rendered = format!("{key:?}");
    assert!(rendered.contains("redacted"));
    assert!(!rendered.contains("000102"));
    assert!(!rendered.contains(&key.encode()));
}

fn fixture_value(name: &str) -> String {
    let fixture = include_str!("fixtures/recovery_key.txt");
    fixture
        .lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(" = "))
        .unwrap()
        .to_string()
}

fn hex_bytes(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn recovery_payload_and_text_match_the_pinned_known_answer() {
    let key = RecoveryKey::from_secret_bytes(SECRET);
    let payload: [u8; 35] = hex_bytes(&fixture_value("payload")).try_into().unwrap();
    assert_eq!(key.expose_payload(), &payload);
    assert_eq!(key.encode(), fixture_value("text"));
    let parsed = RecoveryKey::parse(&fixture_value("text")).unwrap();
    assert!(parsed.ct_eq(&key));
    let checksum: [u8; 2] = hex_bytes(&fixture_value("checksum")).try_into().unwrap();
    let prefix: &[u8; 33] = key.expose_payload()[..33].try_into().unwrap();
    assert_eq!(unifs_crypto::recovery_checksum(prefix), checksum);
}

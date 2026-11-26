//! Integration tests for specs/unifs-oauth-kit.md §11 micro-feature 4
//! (pkce_verifier, §4.1, §5.1).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;

use unifs_oauth_kit::{generate_pkce, ErrorKindOf, SecretValue};
use unifs_support::{Error as SupportError, Rng};
use unifs_types::ErrorKind;

/// Fills every byte with one constant; deterministic known answers (§12).
struct ConstantRng(u8);

impl Rng for ConstantRng {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), SupportError> {
        dest.fill(self.0);
        Ok(())
    }
}

/// Always fails; the wrapped entropy error must surface (§4.1).
struct FailingRng;

impl Rng for FailingRng {
    fn fill_bytes(&mut self, _dest: &mut [u8]) -> Result<(), SupportError> {
        Err(SupportError::entropy_unavailable())
    }
}

/// The two 32-byte known answers come from the §12 fixture (§11 item 4).
#[test]
fn fixture_byte_vectors() {
    let text = fs::read_to_string("tests/fixtures/pkce_vectors.txt").unwrap();
    let mut rows = 0;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split('|');
        if fields.next().unwrap() != "bytes" {
            continue;
        }
        let byte_hex = fields.next().unwrap();
        let expected = fields.next().unwrap();
        assert!(fields.next().is_none(), "extra field in {line}");
        let byte = u8::from_str_radix(byte_hex, 16).unwrap();
        let (verifier, _challenge) = generate_pkce(&mut ConstantRng(byte)).unwrap();
        assert_eq!(verifier.bytes(), expected.as_bytes(), "byte {byte_hex}");
        rows += 1;
    }
    assert_eq!(rows, 2, "the fixture must hold both constant-byte vectors");
}

/// 32 zero bytes give 43 `A` (§12 fixture; §5.1).
#[test]
fn zero_bytes_give_forty_three_a() {
    let (verifier, _challenge) = generate_pkce(&mut ConstantRng(0x00)).unwrap();
    assert_eq!(verifier.bytes(), b"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".as_slice());
    assert_eq!(verifier.len(), 43);
}

/// 32 bytes of 0xFF give 42 `_` followed by `8` (§12 fixture; §5.2).
#[test]
fn high_bytes_give_underscores_and_an_eight() {
    let (verifier, _challenge) = generate_pkce(&mut ConstantRng(0xFF)).unwrap();
    let text = verifier.bytes();
    assert_eq!(text.len(), 43);
    let head = text.get(..42).unwrap_or_default();
    assert!(head.iter().all(|c| *c == b'_'), "first 42 chars: {text:?}");
    assert_eq!(text.get(42).copied(), Some(b'8'));
}

/// The verifier is secret: its Debug is redacted (§9).
#[test]
fn verifier_debug_is_redacted() {
    let (verifier, _challenge) = generate_pkce(&mut ConstantRng(0x42)).unwrap();
    assert_eq!(format!("{verifier:?}"), "[redacted]");
}

/// A fill failure returns the wrapped entropy error and produces no verifier.
#[test]
fn fill_failure_is_wrapped_entropy_error() {
    let err = generate_pkce(&mut FailingRng).unwrap_err();
    assert_eq!(err.code(), "support.rng.entropy_unavailable");
    assert_eq!(err.kind(), ErrorKind::Bug);
    assert_eq!(ErrorKindOf::error_kind_of(&err), ErrorKind::Bug);
}

/// The verifier is 43 base64url characters from the 32 random bytes the Rng
/// produced (§5.1): the constant-Rng bytes appear nowhere raw in the text.
#[test]
fn verifier_text_is_the_encoded_randomness() {
    let (verifier, _) = generate_pkce(&mut ConstantRng(0x00)).unwrap();
    let raw = SecretValue::from_bytes(vec![0_u8; 32]);
    assert_ne!(verifier.bytes(), raw.bytes());
    assert!(verifier.bytes().iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-' || *c == b'_'));
}

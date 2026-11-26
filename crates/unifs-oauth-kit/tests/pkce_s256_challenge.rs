//! Known-answer tests for specs/unifs-oauth-kit.md §11 micro-feature 5
//! (pkce_s256_challenge, §4.1, §5.2).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;

use unifs_oauth_kit::{challenge_of, Error, ErrorDetail};

/// The RFC 7636 Appendix B pair comes from the §12 fixture (§11 item 5).
#[test]
fn fixture_rfc7636_pair() {
    let text = fs::read_to_string("tests/fixtures/pkce_vectors.txt").unwrap();
    let mut rows = 0;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split('|');
        if fields.next().unwrap() != "rfc7636" {
            continue;
        }
        let verifier = fields.next().unwrap();
        let expected = fields.next().unwrap();
        assert!(fields.next().is_none(), "extra field in {line}");
        assert_eq!(challenge_of(verifier).unwrap(), expected);
        rows += 1;
    }
    assert_eq!(rows, 1, "the fixture must hold the RFC 7636 pair");
}

/// RFC 7636 Appendix B vector (§12 fixture).
#[test]
fn rfc_7636_appendix_b_vector() {
    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    let expected = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
    assert_eq!(challenge_of(verifier).unwrap(), expected);
}

/// A valid 43-character verifier gives a 43-character challenge (§5.1, §5.2).
#[test]
fn challenge_length_matches_verifier() {
    let verifier = "A".repeat(43);
    let challenge = challenge_of(&verifier).unwrap();
    assert_eq!(challenge.len(), 43);
    assert!(challenge.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
}

/// A verifier of 42 characters is `oauth.pkce.verifier_invalid` with
/// `length` and the actual length (§7.2).
#[test]
fn verifier_too_short_is_rejected() {
    let err = challenge_of(&"A".repeat(42)).unwrap_err();
    assert_eq!(err.code(), "oauth.pkce.verifier_invalid");
    assert_eq!(err.detail(), "length");
    assert_eq!(err.length(), Some(42));
}

/// A verifier of 129 characters is `oauth.pkce.verifier_invalid` with
/// `length` and the actual length (§7.2).
#[test]
fn verifier_too_long_is_rejected() {
    let err = challenge_of(&"A".repeat(129)).unwrap_err();
    assert_eq!(err.code(), "oauth.pkce.verifier_invalid");
    assert_eq!(err.detail(), "length");
    assert_eq!(err.length(), Some(129));
}

/// A character outside the base64url alphabet is rejected with `alphabet`
/// and the actual length (§7.2).
#[test]
fn verifier_foreign_character_is_rejected() {
    let mut verifier = "A".repeat(43);
    verifier.replace_range(5..6, "+");
    let err = challenge_of(&verifier).unwrap_err();
    assert_eq!(err.code(), "oauth.pkce.verifier_invalid");
    assert_eq!(err.detail(), "alphabet");
    assert_eq!(err.length(), Some(43));
}

/// Only the S256 method exists; there is no plain-method entry point, so the
/// transform is deterministic for the same verifier (§4.1).
#[test]
fn challenge_is_deterministic() {
    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    assert_eq!(challenge_of(verifier).unwrap(), challenge_of(verifier).unwrap());
}

/// The two error details are the only shapes of `verifier_invalid` (§7.2).
#[test]
fn detail_enum_covers_both_shapes() {
    let _length = Error::pkce_verifier_invalid(ErrorDetail::Length, 0);
    let _alphabet = Error::pkce_verifier_invalid(ErrorDetail::Alphabet, 0);
}

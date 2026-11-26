//! Integration tests for specs/unifs-oauth-kit.md §11 micro-feature 1
//! (secret_values, §3, §9, §5.1).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fmt::Debug;

use unifs_oauth_kit::SecretValue;

/// The verifier, state and code wrapper: `Debug` is `[redacted]` (§9).
#[test]
fn debug_is_redacted() {
    let secret = SecretValue::from_bytes(b"43 chars of secret material".to_vec());
    let rendered: &dyn Debug = &secret;
    assert_eq!(format!("{rendered:?}"), "[redacted]");
}

/// Explicit wipe leaves the length and zeroes the bytes (§9 zeroization).
#[test]
fn explicit_wipe_zeroes_but_keeps_length() {
    let mut secret = SecretValue::from_bytes(vec![0xAB_u8; 7]);
    assert_eq!(secret.len(), 7);
    assert_eq!(secret.bytes(), &[0xAB; 7]);
    secret.wipe();
    assert_eq!(secret.len(), 7);
    assert!(secret.bytes().iter().all(|byte| *byte == 0));
}

/// Wiping an empty value is a no-op.
#[test]
fn wipe_empty_is_noop() {
    let mut secret = SecretValue::from_bytes(Vec::new());
    secret.wipe();
    assert_eq!(secret.len(), 0);
}

/// Length and byte access round-trip through the constructor (§5.1).
#[test]
fn bytes_round_trip() {
    let raw = vec![1_u8, 2, 3, 4];
    let secret = SecretValue::from_bytes(raw.clone());
    assert_eq!(secret.bytes(), raw.as_slice());
    assert!(!secret.is_empty());
}

/// A drop must not panic and the value must be clonable as an owned value (§6.5).
#[test]
fn clone_and_drop() {
    let secret = SecretValue::from_bytes(vec![7_u8; 43]);
    let copy = secret.clone();
    assert_eq!(copy.bytes(), secret.bytes());
    drop(copy);
    drop(secret);
}

/// Equality is length-checked and byte-wise; `ct_eq` is the explicit
/// constant-time form (§4.2, §9).
#[test]
fn equality_matches_bytes() {
    let a = SecretValue::from_bytes(b"secret".to_vec());
    let b = SecretValue::from_bytes(b"secret".to_vec());
    let c = SecretValue::from_bytes(b"secreu".to_vec());
    let d = SecretValue::from_bytes(b"secret!".to_vec());
    assert!(a == b);
    assert!(a.ct_eq(&b));
    assert!(a != c);
    assert!(!a.ct_eq(&c));
    assert!(a != d);
    assert!(!a.ct_eq(&d));
    assert!(SecretValue::from_bytes(Vec::new()) == SecretValue::from_bytes(Vec::new()));
}

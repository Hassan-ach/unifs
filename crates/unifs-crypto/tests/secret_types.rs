#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use unifs_crypto::{SecretBytes, SecretKey};
use unifs_support::test_util::{FailingRng, FixedSeedRng};

#[test]
fn generated_keys_are_deterministic_for_a_fixed_seed_and_differ_across_seeds() {
    let first = SecretKey::generate(&mut FixedSeedRng::new(7)).unwrap();
    let second = SecretKey::generate(&mut FixedSeedRng::new(7)).unwrap();
    let other = SecretKey::generate(&mut FixedSeedRng::new(8)).unwrap();
    assert!(first.ct_eq(&second));
    assert!(!first.ct_eq(&other));
}

#[test]
fn key_debug_redacts_every_byte() {
    let key = SecretKey::from_bytes([0xAB; 32]);
    let rendered = format!("{key:?}");
    assert!(rendered.contains("redacted"));
    assert!(!rendered.contains("ab"));
    assert!(!rendered.contains("171"));
}

#[test]
fn secret_bytes_debug_redacts_content_and_reports_only_length() {
    let secret = SecretBytes::from_vec(vec![0x5A; 11]);
    let rendered = format!("{secret:?}");
    assert!(rendered.contains("redacted"));
    assert!(rendered.contains("11"));
    assert!(!rendered.contains("90"));
    assert!(!rendered.contains("5a"));
}

#[test]
fn secret_bytes_can_be_released_once() {
    let secret = SecretBytes::from_vec(vec![1, 2, 3]);
    assert_eq!(secret.len(), 3);
    assert!(!secret.is_empty());
    assert!(SecretBytes::from_vec(Vec::new()).is_empty());
    assert_eq!(secret.expose(), &[1, 2, 3]);
    assert_eq!(secret.into_vec(), vec![1, 2, 3]);
}

#[test]
fn entropy_failure_maps_to_the_rng_code() {
    let error = SecretKey::generate(&mut FailingRng).unwrap_err();
    assert_eq!(error.code(), "crypto.rng.entropy_unavailable");
    assert_eq!(error.stable_kind(), unifs_types::ErrorKind::Bug);
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use unifs_credstore::SecretBytes;
use zeroize::Zeroize;

const VAULT_KEY_BLOB: &[u8] = &[0xde, 0xad, 0xbe, 0xef, 0x01, 0x23, 0x45, 0x67];

#[test]
fn accessors_return_the_supplied_bytes() {
    let secret = SecretBytes::new(VAULT_KEY_BLOB.to_vec());
    assert_eq!(secret.as_bytes(), VAULT_KEY_BLOB);
    assert_eq!(secret.len(), VAULT_KEY_BLOB.len());
    assert!(!secret.is_empty());
}

#[test]
fn empty_secret_is_allowed() {
    let secret = SecretBytes::new(Vec::new());
    assert_eq!(secret.as_bytes(), &[] as &[u8]);
    assert_eq!(secret.len(), 0);
    assert!(secret.is_empty());
}

#[test]
fn debug_is_exactly_redacted() {
    let secret = SecretBytes::new(VAULT_KEY_BLOB.to_vec());
    assert_eq!(format!("{secret:?}"), "[redacted]");
    assert!(!format!("{secret:?}").contains("222"));
    assert!(!format!("{secret:?}").contains('8'));
}

#[test]
fn zeroize_clears_every_byte() {
    let mut secret = SecretBytes::new(VAULT_KEY_BLOB.to_vec());
    secret.zeroize();
    assert!(secret.is_empty());
    assert_eq!(secret.as_bytes(), &[] as &[u8]);
}

#[test]
fn zeroizing_an_empty_secret_is_a_no_op() {
    let mut secret = SecretBytes::new(Vec::new());
    secret.zeroize();
    assert!(secret.is_empty());
}

#[test]
fn zeroizing_twice_stays_clear() {
    let mut secret = SecretBytes::new(VAULT_KEY_BLOB.to_vec());
    secret.zeroize();
    secret.zeroize();
    assert!(secret.is_empty());
}

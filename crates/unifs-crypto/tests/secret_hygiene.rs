#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use unifs_crypto::{
    encode_keys_blob, EnvelopeKeys, Error, RecoveryKey, SecretBytes, SecretKey, VersionedKey,
};
use unifs_types::KeyVersion;

const KEY_BYTE: u8 = 0x9D;

fn key_lists() -> EnvelopeKeys {
    EnvelopeKeys::new(
        vec![VersionedKey::new(KeyVersion(1), SecretKey::from_bytes([KEY_BYTE; 32]))],
        vec![VersionedKey::new(KeyVersion(2), SecretKey::from_bytes([0xA7; 32]))],
    )
    .unwrap()
}

fn key_hex() -> String {
    "9d".repeat(32)
}

#[test]
fn no_secret_type_reveals_its_bytes_or_recovery_text_in_debug() {
    let secret_key = SecretKey::from_bytes([KEY_BYTE; 32]);
    let secret_bytes = SecretBytes::from_vec(vec![KEY_BYTE; 8]);
    let recovery = RecoveryKey::from_secret_bytes([KEY_BYTE; 32]);
    let recovery_text = recovery.encode();
    let keys = key_lists();
    let rendered = format!("{secret_key:?} {secret_bytes:?} {recovery:?} {keys:?}");
    assert!(!rendered.contains(&key_hex()));
    assert!(!rendered.contains(&recovery_text));
    assert!(!rendered.contains("9d9d9d9d"));
    assert!(!rendered.contains("157"));
}

#[test]
fn the_key_blob_debug_reveals_only_its_length() {
    let blob = encode_keys_blob(&key_lists()).unwrap();
    let rendered = format!("{blob:?}");
    assert!(rendered.contains("redacted"));
    assert!(!rendered.contains(&key_hex()));
    assert!(!rendered.contains("9d"));
}

#[test]
fn errors_carry_only_stable_codes() {
    for error in
        [Error::Aead, Error::Magic, Error::RecoveryChecksum, Error::JournalInvalidTransition]
    {
        let rendered = format!("{error} {error:?}");
        assert!(!rendered.contains("password"));
        assert!(!rendered.contains("secret"));
        assert!(!rendered.contains("9d"));
        assert_eq!(rendered.matches('.').count(), 2);
    }
}

#[test]
fn recovery_parse_errors_never_echo_the_supplied_text() {
    let text = "ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ";
    let error = RecoveryKey::parse(text).unwrap_err();
    let rendered = format!("{error:?} {error}");
    assert!(!rendered.contains("ZZZZ"));
    assert!(!rendered.contains('Z'));
}

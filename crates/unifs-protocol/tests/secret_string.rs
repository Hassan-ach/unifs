#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{decoded, round_trip};
use proptest::prelude::*;
use unifs_protocol::SecretString;

const SECRET_FIXTURE: &str = include_str!("fixtures/secret_value.txt");
const REDACTION: &str = "[redacted]";

fn fixture_secret() -> SecretString {
    SecretString::new(SECRET_FIXTURE.trim().to_owned())
}

#[test]
fn secret_text_is_exposed_without_copying() {
    assert_eq!(fixture_secret().expose_secret(), SECRET_FIXTURE.trim());
}

#[test]
fn debug_and_display_use_the_fixed_redaction_marker() {
    let secret = fixture_secret();
    assert_eq!(format!("{secret:?}"), REDACTION);
    assert_eq!(format!("{secret}"), REDACTION);
}

#[test]
fn debug_and_display_never_contain_any_part_of_the_value() {
    let text = SECRET_FIXTURE.trim();
    let secret = fixture_secret();
    for rendered in [format!("{secret:?}"), format!("{secret}")] {
        assert!(!rendered.contains(text));
        for piece in text.split('-') {
            if piece.len() >= 4 {
                assert!(!rendered.contains(piece));
            }
        }
    }
}

#[test]
fn empty_secret_is_representable_and_redacted() {
    let secret = SecretString::new(String::new());
    assert!(secret.is_empty());
    assert_eq!(secret.expose_secret(), "");
    assert_eq!(format!("{secret:?}"), REDACTION);
}

#[test]
fn borrowed_and_owned_text_convert_into_secrets() {
    let from_str: SecretString = "alpha".into();
    let from_string: SecretString = String::from("bravo").into();
    assert_eq!(from_str.expose_secret(), "alpha");
    assert_eq!(from_string.expose_secret(), "bravo");
    assert_eq!(format!("{from_str:?}"), REDACTION);
    assert_eq!(format!("{from_string:?}"), REDACTION);
}

#[test]
fn secret_serializes_to_the_placeholder_and_never_the_value() {
    let secret = fixture_secret();
    round_trip(&secret);
    let mut bytes = Vec::new();
    ciborium::into_writer(&secret, &mut bytes).unwrap();
    let rendered = String::from_utf8_lossy(&bytes);
    assert!(rendered.contains("[secret]"));
    assert!(!rendered.contains(SECRET_FIXTURE.trim()));
    let restored: SecretString = decoded(&secret);
    assert_eq!(restored.expose_secret(), "[secret]");
    assert_eq!(format!("{restored:?}"), REDACTION);
}

#[test]
fn cloning_preserves_the_value_and_the_redaction() {
    let secret = fixture_secret();
    let clone = secret.clone();
    assert_eq!(clone.expose_secret(), secret.expose_secret());
    assert_eq!(format!("{clone:?}"), REDACTION);
}

proptest! {
    #[test]
    fn arbitrary_text_is_redacted_in_both_formats(text in ".*") {
        let secret = SecretString::new(text.clone());
        let debug = format!("{secret:?}");
        let display = format!("{secret}");
        prop_assert_eq!(debug.as_str(), REDACTION);
        prop_assert_eq!(display.as_str(), REDACTION);
        prop_assert_eq!(secret.expose_secret(), text.as_str());
    }

    #[test]
    fn arbitrary_text_encodes_to_the_same_placeholder_bytes(text in ".*") {
        let mut reference = Vec::new();
        ciborium::into_writer(&SecretString::new("[probe]"), &mut reference).unwrap();
        let mut bytes = Vec::new();
        ciborium::into_writer(&SecretString::new(text), &mut bytes).unwrap();
        prop_assert_eq!(bytes, reference);
    }
}

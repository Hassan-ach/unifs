#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::fs;

use unifs_provider_api::ErrorKind;
use unifs_provider_gdrive::SessionToken;

fn hex_bytes(hex: &str) -> Vec<u8> {
    let compact: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
    compact
        .as_bytes()
        .chunks(2)
        .map(|pair| {
            let text = std::str::from_utf8(pair).expect("hex pairs are ASCII");
            u8::from_str_radix(text, 16).expect("fixture holds hexadecimal")
        })
        .collect()
}

fn fixture() -> Vec<u8> {
    let text = fs::read_to_string("tests/fixtures/session_token_v1.cbor.hex")
        .expect("the fixture must exist");
    let body: String = text.lines().filter(|line| !line.starts_with('#')).collect();
    hex_bytes(&body)
}

#[test]
fn version_one_token_matches_the_golden_bytes() {
    let token = SessionToken::encode("https://example.test/session", 31).expect("encoding works");
    assert_eq!(token.bytes(), fixture().as_slice());
    assert_eq!(token.session_uri(), "https://example.test/session");
    assert_eq!(token.total_size(), 31);
    assert_eq!(token.len(), fixture().len());
    assert!(!token.is_empty());
}

#[test]
fn an_empty_or_oversized_session_uri_cannot_be_encoded() {
    let empty = match SessionToken::encode("", 0) {
        Ok(_) => panic!("an empty URI must fail"),
        Err(error) => error,
    };
    assert_eq!(empty.code(), "provider.upload.session_missing");

    let oversized = "a".repeat(9000);
    let error = match SessionToken::encode(&oversized, 0) {
        Ok(_) => panic!("an oversized URI must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.upload_token.too_long");
}

#[test]
fn a_token_with_an_empty_session_uri_is_session_missing() {
    let bytes = hex_bytes(
        "01 a2 6b 73 65 73 73 69 6f 6e 5f 75 72 69 60 6a 74 6f 74 61 6c 5f 73 69 7a 65 00",
    );
    let error = match SessionToken::decode(&bytes) {
        Ok(_) => panic!("an empty URI must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.upload.session_missing");
}

#[test]
fn golden_token_decodes_to_the_session_uri() {
    let token = SessionToken::decode(&fixture()).expect("decoding works");
    assert_eq!(token.session_uri(), "https://example.test/session");
    assert_eq!(token.total_size(), 31);
}

#[test]
fn debug_is_redacted() {
    let token = SessionToken::encode("https://example.test/session", 31).expect("encoding works");
    assert_eq!(format!("{token:?}"), "[redacted]");
}

#[test]
fn empty_and_oversized_tokens_use_the_upload_token_length_codes() {
    let empty = match SessionToken::decode(&[]) {
        Ok(_) => panic!("empty input must fail"),
        Err(error) => error,
    };
    assert_eq!(empty.code(), "provider.upload_token.empty");
    assert_eq!(unifs_provider_api::error_kind_of(&empty), ErrorKind::Integrity);

    let oversized = vec![1_u8; 8193];
    let long = match SessionToken::decode(&oversized) {
        Ok(_) => panic!("oversized input must fail"),
        Err(error) => error,
    };
    assert_eq!(long.code(), "provider.upload_token.too_long");
}

#[test]
fn legal_length_but_unreadable_tokens_are_session_missing() {
    for bytes in [vec![1_u8], vec![2_u8, 0x60], vec![1_u8, 0x60, 0x00]] {
        let error = match SessionToken::decode(&bytes) {
            Ok(_) => panic!("input {bytes:?} must fail"),
            Err(error) => error,
        };
        assert_eq!(error.code(), "provider.upload.session_missing", "input {bytes:?}");
        assert_eq!(unifs_provider_api::error_kind_of(&error), ErrorKind::NotFound);
    }
}

#[test]
fn explicit_wipe_zeroes_both_the_token_and_the_uri() {
    let mut token =
        SessionToken::encode("https://example.test/session", 31).expect("encoding works");
    let length = token.bytes().len();
    token.wipe();
    assert_eq!(token.bytes().len(), length);
    assert!(token.bytes().iter().all(|byte| *byte == 0));
    assert!(token.session_uri().bytes().all(|byte| byte == 0));
}

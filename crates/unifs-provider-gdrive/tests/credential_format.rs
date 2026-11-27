#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::fs;

use unifs_provider_api::ErrorKind;
use unifs_provider_gdrive::CredentialBlob;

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
    let text = fs::read_to_string("tests/fixtures/credential_blob_v1.cbor.hex")
        .expect("the fixture must exist");
    let body: String = text.lines().filter(|line| !line.starts_with('#')).collect();
    hex_bytes(&body)
}

#[test]
fn version_one_blob_matches_the_golden_bytes() {
    let blob = CredentialBlob::encode_refresh_token("refresh-token-v1").expect("encoding works");
    assert_eq!(blob.bytes(), fixture().as_slice());
    assert_eq!(blob.len(), 18);
}

#[test]
fn golden_blob_decodes_to_the_refresh_token() {
    let blob = CredentialBlob::decode(&fixture()).expect("decoding works");
    assert_eq!(blob.refresh_token(), "refresh-token-v1");
}

#[test]
fn debug_is_redacted_and_no_display_exists() {
    let blob = CredentialBlob::encode_refresh_token("refresh-token-v1").expect("encoding works");
    assert_eq!(format!("{blob:?}"), "[redacted]");
    assert!(!blob.is_empty());
    assert_eq!(blob.len(), 18);
}

#[test]
fn empty_and_oversized_blobs_use_the_credential_length_codes() {
    let empty = match CredentialBlob::decode(&[]) {
        Ok(_) => panic!("empty input must fail"),
        Err(error) => error,
    };
    assert_eq!(empty.code(), "provider.credentials.empty");
    assert_eq!(unifs_provider_api::error_kind_of(&empty), ErrorKind::Integrity);

    let oversized = vec![1_u8; 4097];
    let long = match CredentialBlob::decode(&oversized) {
        Ok(_) => panic!("oversized input must fail"),
        Err(error) => error,
    };
    assert_eq!(long.code(), "provider.credentials.too_long");
    assert_eq!(unifs_provider_api::error_kind_of(&long), ErrorKind::Integrity);
}

#[test]
fn an_empty_refresh_token_cannot_be_encoded() {
    let error = match CredentialBlob::encode_refresh_token("") {
        Ok(_) => panic!("an empty token must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.credentials.rejected");
}

#[test]
fn legal_length_but_unreadable_blobs_are_rejected() {
    for bytes in [vec![1_u8], vec![2_u8, 0x60], vec![1_u8, 0x60], vec![1_u8, 0x60, 0x00]] {
        let error = match CredentialBlob::decode(&bytes) {
            Ok(_) => panic!("input {bytes:?} must fail"),
            Err(error) => error,
        };
        assert_eq!(error.code(), "provider.credentials.rejected", "input {bytes:?}");
    }
}

#[test]
fn explicit_wipe_zeroes_the_bytes_and_keeps_the_length() {
    let mut blob =
        CredentialBlob::encode_refresh_token("refresh-token-v1").expect("encoding works");
    let length = blob.len();
    blob.wipe();
    assert_eq!(blob.len(), length);
    assert!(blob.bytes().iter().all(|byte| *byte == 0));
}

#[test]
fn blob_boundaries_accept_two_bytes_and_reject_token_text_past_the_bound() {
    let shortest = CredentialBlob::encode_refresh_token("a").expect("one character is accepted");
    assert_eq!(shortest.len(), 3);
    assert_eq!(shortest.refresh_token(), "a");

    let too_long = "a".repeat(4095);
    let error = match CredentialBlob::encode_refresh_token(&too_long) {
        Ok(_) => panic!("a token past the total bound must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.credentials.too_long");

    let token_past_its_own_bound = "a".repeat(4096);
    let error = match CredentialBlob::encode_refresh_token(&token_past_its_own_bound) {
        Ok(_) => panic!("a token past its own bound must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.credentials.too_long");
}

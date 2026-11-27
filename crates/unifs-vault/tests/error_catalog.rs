#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;

use unifs_support::ErrorKindOf;
use unifs_types::{ErrorKind, ProviderObjectId};

use unifs_vault::Error;

fn fixture_rows() -> Vec<(String, String)> {
    let path = format!("{}/tests/fixtures/error_catalog.txt", env!("CARGO_MANIFEST_DIR"));
    let text = fs::read_to_string(path).expect("error catalog fixture");
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (code, kind) = line.split_once('\t').expect("tab separated row");
            (code.to_owned(), kind.to_owned())
        })
        .collect()
}

#[test]
fn catalog_matches_the_fixture_and_every_kind() {
    let expected = fixture_rows();
    let actual: Vec<(String, String)> = Error::catalog()
        .iter()
        .map(|(code, kind)| ((*code).to_owned(), format!("{kind:?}")))
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn catalog_codes_are_unique_and_non_empty() {
    let mut codes: Vec<&str> = Error::catalog().iter().map(|(code, _)| *code).collect();
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), Error::catalog().len());
    assert!(Error::catalog().iter().all(|(code, _)| !code.is_empty()));
}

#[test]
fn crypto_errors_keep_their_code_and_kind() {
    let error = Error::from(unifs_crypto::Error::Aead);
    assert_eq!(error.code(), "crypto.integrity.aead");
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
    assert_eq!(error.error_kind_of(), ErrorKind::Integrity);
    assert_eq!(error.to_string(), "crypto.integrity.aead");
}

#[test]
fn types_errors_keep_their_code_and_kind() {
    let invalid = ProviderObjectId::new("x".repeat(300)).unwrap_err();
    let error = Error::from(invalid);
    assert_eq!(error.code(), "types.parse.provider_object_id.too_long");
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
}

#[test]
fn debug_output_is_the_stable_code_without_payload_bytes() {
    let error = Error::from(unifs_crypto::Error::Compression);
    let debug = format!("{error:?}");
    assert!(debug.contains("crypto.integrity.compression"));
    assert!(!debug.contains("key"));
    assert!(!debug.to_lowercase().contains("plaintext"));
}

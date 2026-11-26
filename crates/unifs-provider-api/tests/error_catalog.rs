//! specs/unifs-provider-api.md §11 micro-feature 10: closed error catalog.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use unifs_provider_api::{error_kind_of, retry_after_ms, Error};
use unifs_types::ErrorKind;

const FIXTURE: &str = include_str!("fixtures/error_kinds.txt");

fn parse_kind(value: &str) -> ErrorKind {
    match value {
        "Transient" => ErrorKind::Transient,
        "RateLimited" => ErrorKind::RateLimited,
        "AuthExpired" => ErrorKind::AuthExpired,
        "QuotaExceeded" => ErrorKind::QuotaExceeded,
        "NotFound" => ErrorKind::NotFound,
        "Integrity" => ErrorKind::Integrity,
        "Conflict" => ErrorKind::Conflict,
        "UserActionRequired" => ErrorKind::UserActionRequired,
        "Bug" => ErrorKind::Bug,
        other => panic!("unknown kind in error_kinds.txt: {other}"),
    }
}

fn error_for_code(code: &str) -> Error {
    match code {
        "provider.credentials.empty" => Error::credentials_empty(0, 4096),
        "provider.credentials.too_long" => Error::credentials_too_long(4097, 4096),
        "provider.upload_token.empty" => Error::upload_token_empty(0, 8192),
        "provider.upload_token.too_long" => Error::upload_token_too_long(8193, 8192),
        "provider.object_name.invalid" => Error::object_name_invalid(),
        "provider.mime_type.invalid" => Error::mime_type_invalid(),
        "provider.display_identifier.invalid" => Error::display_identifier_invalid(),
        "provider.object_id.invalid" => Error::object_id_invalid(),
        "provider.object_info.timestamp" => Error::object_info_timestamp(),
        "provider.checksum.invalid" => Error::checksum_invalid(),
        "provider.list.page_token.too_long" => Error::list_page_token_too_long(1025, 1024),
        "provider.download.short" => Error::download_short(),
        "provider.credentials.rejected" => Error::credentials_rejected(),
        "provider.auth.expired" => Error::auth_expired(),
        "provider.authorize.browser_failed" => Error::authorize_browser_failed(),
        "provider.cancelled" => Error::cancelled(),
        "provider.rate_limited" => Error::rate_limited(None),
        "provider.quota_exceeded" => Error::quota_exceeded(None),
        "provider.upload.session_missing" => Error::upload_session_missing(),
        "provider.stat.not_found" => Error::stat_not_found(),
        "provider.delete.not_found" => Error::delete_not_found(),
        "provider.download.not_found" => Error::download_not_found(),
        "provider.location.not_found" => Error::location_not_found(),
        "provider.transient" => Error::transient(),
        "provider.capabilities.alignment" => Error::capabilities_alignment(),
        "provider.list.page_size" => Error::list_page_size(0),
        "provider.list.page_too_large" => Error::list_page_too_large(),
        "provider.list.duplicate_id" => Error::list_duplicate_id(),
        "provider.upload.piece_rule" => Error::piece_rule("misaligned", 16, 100, 0, 8),
        "provider.upload.confirmed_offset" => Error::confirmed_offset("unaligned", 16, 100, 8),
        "provider.upload.offset_mismatch" => Error::upload_offset_mismatch(4, 8),
        "provider.upload.incomplete" => Error::upload_incomplete(8, 10),
        "provider.download.range_unsupported" => Error::download_range_unsupported(),
        "provider.download.range_empty" => Error::download_range_empty(10),
        "provider.download.chunk_size" => Error::download_chunk_size(0),
        "provider.find.unsorted" => Error::find_unsorted(),
        "provider.find.duplicate_id" => Error::find_duplicate_id(),
        "provider.authorize.url_invalid" => Error::authorize_url_invalid(),
        "provider.internal" => Error::internal(),
        other => panic!("no constructor for fixture code: {other}"),
    }
}

fn catalog_errors() -> Vec<Error> {
    FIXTURE
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .map(|line| {
            let parts: Vec<&str> = line.split('|').collect();
            error_for_code(parts[0])
        })
        .collect()
}

#[test]
fn only_constructors_can_build_an_error() {
    // specs/unifs-provider-api.md §7.1: variants stay private; builders stay in the crate.
    let source = include_str!("../src/error.rs");
    assert!(source.contains("enum Catalog {"), "catalog variants must be private");
    assert!(!source.contains("pub enum Error"), "Error must not be a public enum");
    assert!(
        !source.contains("\n    pub fn identity") && !source.contains("\n    pub fn with_"),
        "context builders are still public"
    );
}

#[test]
fn error_context_does_not_carry_a_location_kind() {
    // specs/unifs-provider-api.md §7.1: context is numeric, with no location kind.
    let source = include_str!("../src/error.rs");
    assert!(!source.contains("location_kind"), "error context still carries a location kind");
}

#[test]
fn session_busy_is_absent_from_the_catalog() {
    // specs/unifs-provider-api.md §6.6, §7.2: overlap cannot be expressed, so the code is gone.
    for line in FIXTURE.lines() {
        assert!(!line.contains("session_busy"), "retired code still listed: {line}");
    }
}

#[test]
fn every_section_7_2_code_maps_to_exactly_one_kind() {
    // specs/unifs-provider-api.md §7.2 and fixtures/error_kinds.txt.
    let mut rows = 0;
    for line in FIXTURE.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split('|').collect();
        let error = error_for_code(parts[0]);
        assert_eq!(error.code(), parts[0], "fixture row: {line}");
        assert_eq!(error_kind_of(&error), parse_kind(parts[1]), "fixture row: {line}");
        rows += 1;
    }
    assert_eq!(rows, 39, "fixture must cover every section 7.2 code");
}

#[test]
fn no_catalog_code_maps_to_conflict() {
    for error in catalog_errors() {
        assert_ne!(error_kind_of(&error), ErrorKind::Conflict, "code: {}", error.code());
    }
}

#[test]
fn retry_after_is_transported_only_for_rate_and_quota_errors() {
    let present = Error::rate_limited(Some(250));
    assert_eq!(present.detail(), "retry_after");
    assert_eq!(retry_after_ms(&present), Some(250));

    let zero = Error::quota_exceeded(Some(0));
    assert_eq!(zero.detail(), "retry_after");
    assert_eq!(retry_after_ms(&zero), Some(0));

    let absent = Error::rate_limited(None);
    assert_eq!(absent.detail(), "none");
    assert_eq!(retry_after_ms(&absent), None);

    let quota_absent = Error::quota_exceeded(None);
    assert_eq!(quota_absent.detail(), "none");
    assert_eq!(retry_after_ms(&quota_absent), None);

    for error in catalog_errors() {
        if !matches!(error.code(), "provider.rate_limited" | "provider.quota_exceeded") {
            assert_eq!(retry_after_ms(&error), None, "code: {}", error.code());
        }
    }
}

#[test]
fn rendered_errors_hide_secrets_urls_and_provider_text() {
    let secret = "secret-sample-abcdef";
    let url = "https://provider.example/callback?code=do-not-leak";
    let provider_sentence = "Provider replied: invalid credentials for user@example.test";

    for error in catalog_errors() {
        let debug = format!("{error:?}");
        let display = format!("{error}");
        for needle in [secret, url, provider_sentence] {
            assert!(!debug.contains(needle), "Debug leaked text for {}", error.code());
            assert!(!display.contains(needle), "Display leaked text for {}", error.code());
        }
    }
}

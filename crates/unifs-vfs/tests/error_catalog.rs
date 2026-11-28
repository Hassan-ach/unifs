#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod fixtures;

use fixtures::pairs;
use unifs_types::ErrorKind;
use unifs_vfs::Error;

const ERROR_KINDS: &str = include_str!("fixtures/error_kinds.txt");

fn kind_from_text(text: &str) -> ErrorKind {
    match text {
        "Transient" => ErrorKind::Transient,
        "RateLimited" => ErrorKind::RateLimited,
        "AuthExpired" => ErrorKind::AuthExpired,
        "QuotaExceeded" => ErrorKind::QuotaExceeded,
        "NotFound" => ErrorKind::NotFound,
        "Integrity" => ErrorKind::Integrity,
        "Conflict" => ErrorKind::Conflict,
        "UserActionRequired" => ErrorKind::UserActionRequired,
        "Bug" => ErrorKind::Bug,
        other => panic!("unknown kind {other}"),
    }
}

#[test]
fn every_error_code_has_the_fixture_kind() {
    let rows = pairs(ERROR_KINDS);
    assert_eq!(rows.len(), Error::ALL.len());
    for (code, kind_text) in rows {
        let error = Error::ALL
            .into_iter()
            .find(|error| error.code() == code)
            .unwrap_or_else(|| panic!("missing error for {code}"));
        assert_eq!(error.kind(), kind_from_text(&kind_text), "kind mismatch for {code}");
    }
}

#[test]
fn error_codes_are_unique() {
    let mut codes: Vec<_> = Error::ALL.iter().map(|error| error.code()).collect();
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), Error::ALL.len());
}

#[test]
fn display_is_the_stable_code() {
    for error in Error::ALL {
        assert_eq!(error.to_string(), error.code());
    }
}

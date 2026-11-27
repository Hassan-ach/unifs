#![allow(clippy::unwrap_used, clippy::expect_used)]

use unifs_oauth_kit::{Error, ErrorDetail};
use unifs_support::Error as SupportError;
use unifs_support::ErrorKindOf;
use unifs_types::ErrorKind;

#[test]
fn codes_are_exact_strings() {
    assert_eq!(
        Error::pkce_verifier_invalid(ErrorDetail::Length, 5).code(),
        "oauth.pkce.verifier_invalid"
    );
    assert_eq!(Error::redirect_path_invalid(9).code(), "oauth.redirect.path_invalid");
    assert_eq!(Error::listener_bind_failed().code(), "oauth.listener.bind_failed");
    assert_eq!(Error::listener_io_failed().code(), "oauth.listener.io_failed");
    assert_eq!(Error::listener_runtime_unavailable().code(), "oauth.listener.runtime_unavailable");
    assert_eq!(Error::wait_timeout().code(), "oauth.wait.timeout");
    assert_eq!(Error::wait_cancelled().code(), "oauth.wait.cancelled");
    assert_eq!(Error::browser_failed().code(), "oauth.browser.failed");
    assert_eq!(Error::redirect_denied().code(), "oauth.redirect.denied");
    assert_eq!(Error::state_mismatch().code(), "oauth.redirect.state_mismatch");
    assert_eq!(Error::redirect_malformed().code(), "oauth.redirect.malformed");
}

#[test]
fn kinds_match_expected_error_codes() {
    assert_eq!(Error::pkce_verifier_invalid(ErrorDetail::Length, 5).kind(), ErrorKind::Bug);
    assert_eq!(Error::pkce_verifier_invalid(ErrorDetail::Alphabet, 5).kind(), ErrorKind::Bug);
    assert_eq!(Error::redirect_path_invalid(9).kind(), ErrorKind::Bug);
    assert_eq!(Error::listener_bind_failed().kind(), ErrorKind::Transient);
    assert_eq!(Error::listener_io_failed().kind(), ErrorKind::Transient);
    assert_eq!(Error::listener_runtime_unavailable().kind(), ErrorKind::Bug);
    assert_eq!(Error::wait_timeout().kind(), ErrorKind::UserActionRequired);
    assert_eq!(Error::wait_cancelled().kind(), ErrorKind::UserActionRequired);
    assert_eq!(Error::browser_failed().kind(), ErrorKind::UserActionRequired);
    assert_eq!(Error::redirect_denied().kind(), ErrorKind::UserActionRequired);
    assert_eq!(Error::state_mismatch().kind(), ErrorKind::Integrity);
    assert_eq!(Error::redirect_malformed().kind(), ErrorKind::Integrity);

    assert_eq!(Error::from(SupportError::entropy_unavailable()).kind(), ErrorKind::Bug);
    assert_eq!(Error::from(SupportError::invalid_timestamp()).kind(), ErrorKind::Bug);
}

#[test]
fn wrapped_support_errors_keep_codes() {
    let wrapped = Error::from(SupportError::entropy_unavailable());
    assert_eq!(wrapped.code(), "support.rng.entropy_unavailable");
    let wrapped = Error::from(SupportError::invalid_timestamp());
    assert_eq!(wrapped.code(), "support.clock.invalid_timestamp");
}

#[test]
fn error_kind_of_trait_matches() {
    assert_eq!(Error::state_mismatch().error_kind_of(), ErrorKind::Integrity);
    assert_eq!(Error::listener_bind_failed().error_kind_of(), ErrorKind::Transient);
    assert_eq!(Error::from(SupportError::entropy_unavailable()).error_kind_of(), ErrorKind::Bug);
}

#[test]
fn detail_tokens() {
    assert_eq!(Error::pkce_verifier_invalid(ErrorDetail::Length, 5).detail(), "length");
    assert_eq!(Error::pkce_verifier_invalid(ErrorDetail::Alphabet, 5).detail(), "alphabet");
    assert_eq!(Error::redirect_path_invalid(9).detail(), "redirect_path");
    assert_eq!(Error::listener_bind_failed().detail(), "bind");
    assert_eq!(Error::listener_io_failed().detail(), "accept");
    assert_eq!(Error::listener_runtime_unavailable().detail(), "runtime");
    assert_eq!(Error::wait_timeout().detail(), "timeout");
    assert_eq!(Error::wait_cancelled().detail(), "cancelled");
    assert_eq!(Error::browser_failed().detail(), "browser");
    assert_eq!(Error::redirect_denied().detail(), "denied");
    assert_eq!(Error::state_mismatch().detail(), "state");
    assert_eq!(Error::redirect_malformed().detail(), "malformed");
}

#[test]
fn numeric_context() {
    let err = Error::pkce_verifier_invalid(ErrorDetail::Length, 17);
    assert_eq!(err.length(), Some(17));
    assert_eq!(Error::redirect_path_invalid(9).length(), Some(9));
    assert_eq!(Error::wait_timeout().length(), None);

    assert_eq!(Error::redirect_path_invalid(9).max_redirect_path(), Some(128));
    assert_eq!(Error::wait_timeout().max_redirect_path(), None);
}

#[test]
fn rendering_carries_no_secret_material() {
    const SECRET: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    const URL: &str = "http://127.0.0.1:49152/cb";
    const PATH: &str = "/oauth/callback";

    let samples = vec![
        Error::pkce_verifier_invalid(ErrorDetail::Alphabet, 5),
        Error::redirect_path_invalid(9),
        Error::listener_bind_failed(),
        Error::listener_io_failed(),
        Error::wait_timeout(),
        Error::wait_cancelled(),
        Error::browser_failed(),
        Error::redirect_denied(),
        Error::state_mismatch(),
        Error::redirect_malformed(),
        Error::from(SupportError::entropy_unavailable()),
        Error::from(SupportError::invalid_timestamp()),
    ];
    for err in &samples {
        let debug = format!("{err:?}");
        let display = format!("{err}");
        for leak in [SECRET, URL, PATH] {
            assert!(!debug.contains(leak), "Debug leaked {leak}: {debug}");
            assert!(!display.contains(leak), "Display leaked {leak}: {display}");
        }
    }
}

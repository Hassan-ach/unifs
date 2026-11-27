#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::num::NonZeroU16;

use unifs_oauth_kit::build_redirect_uri;

const PORT_ONE: NonZeroU16 = NonZeroU16::MIN;
const PORT_MAX: NonZeroU16 = NonZeroU16::MAX;

#[test]
fn host_is_loopback_ip_never_localhost() {
    let uri = build_redirect_uri(PORT_ONE, "/cb").unwrap();
    assert!(uri.starts_with("http://127.0.0.1:1/"));
    assert!(!uri.contains("localhost"));
    let uri = build_redirect_uri(PORT_MAX, "/cb").unwrap();
    assert!(uri.contains("127.0.0.1:65535/cb"));
    assert!(!uri.contains("localhost"));
}

#[test]
fn path_length_bounds_accepted() {
    assert!(build_redirect_uri(PORT_ONE, "/x").is_ok());
    let long = format!("/{}", "a".repeat(127));
    assert_eq!(long.len(), 128);
    let uri = build_redirect_uri(PORT_ONE, &long).unwrap();
    assert!(uri.ends_with(&long));
}

#[test]
fn empty_path_rejected_with_length_context_only() {
    let err = build_redirect_uri(PORT_ONE, "").unwrap_err();
    assert_eq!(err.code(), "oauth.redirect.path_invalid");
    assert_eq!(err.length(), Some(0));
    assert_eq!(err.max_redirect_path(), Some(128));
    let rendered = format!("{err}");
    assert!(!rendered.contains('/'), "error carries path text: {rendered}");
}

#[test]
fn too_long_path_rejected() {
    let long = format!("/{}", "a".repeat(128));
    assert_eq!(long.len(), 129);
    let err = build_redirect_uri(PORT_ONE, &long).unwrap_err();
    assert_eq!(err.code(), "oauth.redirect.path_invalid");
    assert_eq!(err.length(), Some(129));
}

#[test]
fn path_without_leading_slash_rejected() {
    let err = build_redirect_uri(PORT_ONE, "cb").unwrap_err();
    assert_eq!(err.code(), "oauth.redirect.path_invalid");
    assert_eq!(err.length(), Some(2));
}

#[test]
fn path_with_space_rejected() {
    let err = build_redirect_uri(PORT_ONE, "/cb token").unwrap_err();
    assert_eq!(err.code(), "oauth.redirect.path_invalid");
    assert_eq!(err.length(), Some(9));
}

#[test]
fn all_allowed_path_characters_accepted() {
    let path = "/A-z.0_9~/sub";
    assert!(build_redirect_uri(PORT_ONE, path).is_ok());
}

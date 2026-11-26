//! specs/unifs-provider-api.md §11 micro-feature 2: names, MIME types, URLs.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use unifs_provider_api::{validate_browser_url, validate_mime_type, validate_object_name, Error};

#[test]
fn object_names_are_one_to_255_ascii_name_bytes() {
    assert_eq!(
        validate_object_name(b"").unwrap_err(),
        Error::object_name_invalid(),
        "specs/unifs-provider-api.md §5.1"
    );
    for accepted in [b"a".as_slice(), b"a.b_c-d".as_slice(), b"0123".as_slice(), &vec![b'a'; 255]] {
        assert_eq!(validate_object_name(accepted).unwrap().as_bytes(), accepted);
    }
    for rejected in [b"a/b".as_slice(), b"a b".as_slice(), "é".as_bytes()] {
        assert_eq!(validate_object_name(rejected).unwrap_err(), Error::object_name_invalid());
    }
    assert_eq!(validate_object_name(&vec![b'a'; 256]).unwrap_err(), Error::object_name_invalid());
}

#[test]
fn mime_types_are_printable_with_exactly_one_separator() {
    for accepted in [b"text/plain".as_slice(), b"a/b".as_slice(), b"text/pl@in".as_slice()] {
        assert_eq!(validate_mime_type(accepted).unwrap().as_bytes(), accepted);
    }
    let max = format!("{}/{}", "a".repeat(127), "b".repeat(127));
    assert_eq!(validate_mime_type(max.as_bytes()).unwrap().as_bytes(), max.as_bytes());

    for rejected in [
        b"textplain".as_slice(),
        b"text/plain extra".as_slice(),
        b"/plain".as_slice(),
        b"text/".as_slice(),
        b"a/b/c".as_slice(),
        &[b'a', b'/', 127],
    ] {
        assert_eq!(validate_mime_type(rejected).unwrap_err(), Error::mime_type_invalid());
    }
    let too_long = format!("{}/{}", "a".repeat(128), "b".repeat(127));
    assert_eq!(validate_mime_type(too_long.as_bytes()).unwrap_err(), Error::mime_type_invalid());
}

#[test]
fn browser_urls_accept_https_or_loopback_http_only() {
    for accepted in [
        b"https://".as_slice(),
        b"https://example.com".as_slice(),
        b"http://127.0.0.1".as_slice(),
        b"http://127.0.0.1:8080/callback".as_slice(),
        b"http://localhost".as_slice(),
    ] {
        assert_eq!(validate_browser_url(accepted).unwrap().as_bytes(), accepted);
    }
    let max = format!("https://{}", "a".repeat(4088));
    assert_eq!(validate_browser_url(max.as_bytes()).unwrap().as_bytes(), max.as_bytes());

    for rejected in
        [b"http://example.com".as_slice(), b"ftp://example.com".as_slice(), b"".as_slice()]
    {
        assert_eq!(validate_browser_url(rejected).unwrap_err(), Error::authorize_url_invalid());
    }
    let too_long = format!("https://{}", "a".repeat(4089));
    assert_eq!(
        validate_browser_url(too_long.as_bytes()).unwrap_err(),
        Error::authorize_url_invalid()
    );
}

#[test]
fn loopback_host_must_end_at_a_delimiter() {
    // specs/unifs-provider-api.md §5.1: the host ends at the string, `/`, `:`, `?`, or `#`.
    for rejected in [b"http://localhost.evil".as_slice(), b"http://127.0.0.1.evil.com".as_slice()] {
        assert_eq!(validate_browser_url(rejected).unwrap_err(), Error::authorize_url_invalid());
    }
    for accepted in [
        b"http://localhost/".as_slice(),
        b"http://localhost:9".as_slice(),
        b"http://localhost?".as_slice(),
        b"http://localhost#frag".as_slice(),
        b"http://127.0.0.1/cb".as_slice(),
    ] {
        assert_eq!(validate_browser_url(accepted).unwrap().as_bytes(), accepted);
    }
}

#[test]
fn url_errors_never_expose_the_url_or_a_length() {
    let url = b"http://secret-website.example/callback?code=s3cr3t";
    let error = validate_browser_url(url).unwrap_err();
    assert_eq!(error.code(), "provider.authorize.url_invalid");
    assert_eq!(error.detail(), "url_invalid");
    assert_eq!(error.context().actual(), None, "specs/unifs-provider-api.md §7.1");
    assert!(!format!("{error:?}").contains("secret-website"));
    assert!(!format!("{error}").contains("s3cr3t"));
}

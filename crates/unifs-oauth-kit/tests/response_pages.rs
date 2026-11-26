//! Known-answer tests for specs/unifs-oauth-kit.md §11 micro-feature 10
//! (response_pages, §5.7, §4).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;

use unifs_oauth_kit::{classify_request, Response, ResponseKind};

const REDIRECT_PATH: &str = "/oauth/callback";
const STATE: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";

fn get(target: &str) -> Vec<u8> {
    format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").into_bytes()
}

/// The success page equals its fixture byte for byte (§12).
#[test]
fn success_page_equals_fixture() {
    let fixture = fs::read("tests/fixtures/success_page.html").unwrap();
    assert_eq!(unifs_oauth_kit::success_page(), fixture.as_slice());
}

/// The failure page equals its fixture byte for byte (§12).
#[test]
fn failure_page_equals_fixture() {
    let fixture = fs::read("tests/fixtures/failure_page.html").unwrap();
    assert_eq!(unifs_oauth_kit::failure_page(), fixture.as_slice());
}

/// The success response has the exact status line, the page headers, and a
/// Content-Length equal to the body length (§5.7).
#[test]
fn success_response_headers() {
    let bytes = ResponseKind::SuccessPage.to_bytes();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(text.starts_with("HTTP/1.1 200 OK\r\n"), "status: {text:?}");
    assert!(text.contains("Content-Type: text/html; charset=utf-8\r\n"));
    let body = unifs_oauth_kit::success_page();
    assert!(text.contains(&format!("Content-Length: {}\r\n", body.len())));
    assert!(text.contains("Connection: close\r\n"));
    assert!(bytes.ends_with(body));
}

/// The failure response has the exact status line and the failure fixture
/// body (§5.7).
#[test]
fn failure_response_headers() {
    let bytes = ResponseKind::FailurePage.to_bytes();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(text.starts_with("HTTP/1.1 400 Bad Request\r\n"), "status: {text:?}");
    let body = unifs_oauth_kit::failure_page();
    assert!(text.contains(&format!("Content-Length: {}\r\n", body.len())));
    assert!(bytes.ends_with(body));
}

/// The 404, 405 and 400 responses have exact status lines and
/// `Content-Length: 0`; the 405 carries `Allow: GET` (§5.7).
#[test]
fn empty_responses_have_exact_status_lines() {
    let not_found = ResponseKind::NotFound.to_bytes();
    assert_eq!(
        not_found,
        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".as_slice()
    );
    let not_allowed = ResponseKind::MethodNotAllowed.to_bytes();
    assert_eq!(
        not_allowed,
        b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\nAllow: GET\r\n\r\n".as_slice()
    );
    let bad_request = ResponseKind::BadRequest.to_bytes();
    assert_eq!(
        bad_request,
        b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".as_slice()
    );
}

/// The pages contain no request data: a callback whose query carries script
/// markup ends with a page that never reflects the markup (§5.7, §9).
#[test]
fn pages_reflect_no_request_data() {
    let evil = "<script>alert(1)</script>";
    let outcome = classify_request(
        &get(&format!("/oauth/callback?code={evil}&state={STATE}")),
        REDIRECT_PATH,
        STATE,
    );
    let response = Response::for_outcome(&outcome);
    let bytes = response.to_bytes();
    let text = String::from_utf8(bytes).unwrap();
    assert!(!text.contains(evil), "page reflected the request: {text}");
    assert!(!text.contains("alert"));
}

/// Every classification outcome maps to the response §5.7 prescribes.
#[test]
fn outcomes_map_to_responses() {
    let cases: &[(&str, &str, ResponseKind)] = &[
        ("GET", &format!("/oauth/callback?code=x&state={STATE}"), ResponseKind::SuccessPage),
        ("GET", "/other", ResponseKind::NotFound),
        ("GET", "", ResponseKind::NotFound),
    ];
    for (method, target, expected) in cases {
        let request = format!("{method} {target} HTTP/1.1\r\n\r\n").into_bytes();
        let response = Response::for_outcome(&classify_request(&request, REDIRECT_PATH, STATE));
        assert_eq!(response.kind(), *expected, "target {target}");
    }
    // A denied callback serves the failure page (§6.2 rule 6: the state
    // must match for the denial to be a callback).
    let request = get(&format!("/oauth/callback?error=x&state={STATE}"));
    let response = Response::for_outcome(&classify_request(&request, REDIRECT_PATH, STATE));
    assert_eq!(response.kind(), ResponseKind::FailurePage);
    // A state-mismatch callback serves the failure page too (§6.2 rule 7).
    let request = get("/oauth/callback?code=x&state=wrong");
    let response = Response::for_outcome(&classify_request(&request, REDIRECT_PATH, STATE));
    assert_eq!(response.kind(), ResponseKind::FailurePage);
    // A malformed callback serves the failure page.
    let request = get("/oauth/callback?code=x");
    let response = Response::for_outcome(&classify_request(&request, REDIRECT_PATH, STATE));
    assert_eq!(response.kind(), ResponseKind::FailurePage);
    // A malformed request line serves the empty 400.
    let request = b"BROKEN\r\n\r\n".to_vec();
    let response = Response::for_outcome(&classify_request(&request, REDIRECT_PATH, STATE));
    assert_eq!(response.kind(), ResponseKind::BadRequest);
    // A non-GET request serves the empty 405.
    let request = b"PUT /oauth/callback HTTP/1.1\r\n\r\n".to_vec();
    let response = Response::for_outcome(&classify_request(&request, REDIRECT_PATH, STATE));
    assert_eq!(response.kind(), ResponseKind::MethodNotAllowed);
}

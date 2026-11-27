#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;

use unifs_oauth_kit::{classify_request, Response};

const REDIRECT_PATH: &str = "/oauth/callback";
const STATE: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";

fn get(target: &str) -> Vec<u8> {
    format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").into_bytes()
}

#[test]
fn success_page_equals_fixture() {
    let fixture = fs::read("tests/fixtures/success_page.html").unwrap();
    assert_eq!(unifs_oauth_kit::success_page(), fixture.as_slice());
}

#[test]
fn failure_page_equals_fixture() {
    let fixture = fs::read("tests/fixtures/failure_page.html").unwrap();
    assert_eq!(unifs_oauth_kit::failure_page(), fixture.as_slice());
}

#[test]
fn success_response_headers() {
    let bytes = Response::SuccessPage.to_bytes();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(text.starts_with("HTTP/1.1 200 OK\r\n"), "status: {text:?}");
    assert!(text.contains("Content-Type: text/html; charset=utf-8\r\n"));
    let body = unifs_oauth_kit::success_page();
    assert!(text.contains(&format!("Content-Length: {}\r\n", body.len())));
    assert!(text.contains("Connection: close\r\n"));
    assert!(bytes.ends_with(body));
}

#[test]
fn failure_response_headers() {
    let bytes = Response::FailurePage.to_bytes();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(text.starts_with("HTTP/1.1 400 Bad Request\r\n"), "status: {text:?}");
    let body = unifs_oauth_kit::failure_page();
    assert!(text.contains(&format!("Content-Length: {}\r\n", body.len())));
    assert!(bytes.ends_with(body));
}

#[test]
fn empty_responses_have_exact_status_lines() {
    let not_found = Response::NotFound.to_bytes();
    assert_eq!(
        not_found,
        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".as_slice()
    );
    let not_allowed = Response::MethodNotAllowed.to_bytes();
    assert_eq!(
        not_allowed,
        b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\nAllow: GET\r\n\r\n".as_slice()
    );
    let bad_request = Response::BadRequest.to_bytes();
    assert_eq!(
        bad_request,
        b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".as_slice()
    );
}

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

#[test]
fn outcomes_map_to_responses() {
    let cases: &[(&str, &str, Response)] = &[
        ("GET", &format!("/oauth/callback?code=x&state={STATE}"), Response::SuccessPage),
        ("GET", "/other", Response::NotFound),
        ("GET", "", Response::NotFound),
    ];
    for (method, target, expected) in cases {
        let request = format!("{method} {target} HTTP/1.1\r\n\r\n").into_bytes();
        let response = Response::for_outcome(&classify_request(&request, REDIRECT_PATH, STATE));
        assert_eq!(response, *expected, "target {target}");
    }

    let request = get(&format!("/oauth/callback?error=x&state={STATE}"));
    let response = Response::for_outcome(&classify_request(&request, REDIRECT_PATH, STATE));
    assert_eq!(response, Response::FailurePage);

    let request = get("/oauth/callback?code=x&state=wrong");
    let response = Response::for_outcome(&classify_request(&request, REDIRECT_PATH, STATE));
    assert_eq!(response, Response::FailurePage);

    let request = get("/oauth/callback?code=x");
    let response = Response::for_outcome(&classify_request(&request, REDIRECT_PATH, STATE));
    assert_eq!(response, Response::FailurePage);

    let request = b"BROKEN\r\n\r\n".to_vec();
    let response = Response::for_outcome(&classify_request(&request, REDIRECT_PATH, STATE));
    assert_eq!(response, Response::BadRequest);

    let request = b"PUT /oauth/callback HTTP/1.1\r\n\r\n".to_vec();
    let response = Response::for_outcome(&classify_request(&request, REDIRECT_PATH, STATE));
    assert_eq!(response, Response::MethodNotAllowed);
}

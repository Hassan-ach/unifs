//! Tests for specs/unifs-oauth-kit.md §11 micro-feature 9
//! (callback_parse, §5.4, §5.5, §6.2): every row of §6.2 with its exact result.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;

use unifs_oauth_kit::{classify_request, CallbackOutcome, RequestOutcome, SecretValue};

const REDIRECT_PATH: &str = "/oauth/callback";
const STATE: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";

fn get(target: &str) -> Vec<u8> {
    format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").into_bytes()
}

/// Maps a fixture expected token to the classification result.
fn expected_outcome(token: &str) -> RequestOutcome {
    if let Some(code) = token.strip_prefix("success:") {
        return RequestOutcome::Callback(CallbackOutcome::Success(SecretValue::from_bytes(
            code.as_bytes().to_vec(),
        )));
    }
    match token {
        "malformed" => RequestOutcome::Malformed,
        "not-get" => RequestOutcome::NotGet,
        "wrong-path" => RequestOutcome::WrongPath,
        "callback-malformed" => RequestOutcome::Callback(CallbackOutcome::Malformed),
        "denied" => RequestOutcome::Callback(CallbackOutcome::Denied),
        "state-mismatch" => RequestOutcome::Callback(CallbackOutcome::StateMismatch),
        other => panic!("unknown expected token {other}"),
    }
}

/// The §12 fixture holds one row per §6.2 rule (§11 item 9).
#[test]
fn fixture_cases() {
    let text = fs::read_to_string("tests/fixtures/callback_cases.txt").unwrap();
    let mut rows = 0;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split('|');
        let method = fields.next().unwrap();
        let target = fields.next().unwrap();
        let version = fields.next().unwrap();
        let headers = fields.next().unwrap();
        let expected = fields.next().unwrap();
        assert!(fields.next().is_none(), "extra field in {line}");
        let target = if target == "@long" {
            // 1 + 4081 bytes plus "GET " and " HTTP/1.1" is a 4097-byte
            // request line including the CRLF, one past the §5.4 bound.
            format!("/{}", "a".repeat(4081))
        } else {
            target.replace("@STATE", STATE)
        };
        let mut request = format!("{method} {target} {version}\r\n");
        match headers {
            "ok" => request.push_str("Host: x\r\n\r\n"),
            "bare-lf" => request.push_str("Host: x\n\r\n"),
            other => panic!("unknown header marker {other}"),
        }
        let outcome = classify_request(request.as_bytes(), REDIRECT_PATH, STATE);
        assert_eq!(expected_outcome(expected), outcome, "row: {line}");
        rows += 1;
    }
    assert_eq!(rows, 14, "the fixture must cover every §6.2 rule");
}

/// Rule 8: GET to the right path with a valid query gives the success
/// classification with the decoded code (§6.2).
#[test]
fn valid_callback_classifies_success() {
    let outcome = classify_request(
        &get(&format!("/oauth/callback?code=xyz&state={STATE}")),
        REDIRECT_PATH,
        STATE,
    );
    match outcome {
        RequestOutcome::Callback(CallbackOutcome::Success(code)) => {
            assert_eq!(code.bytes(), b"xyz");
        }
        other => panic!("expected success, got {other:?}"),
    }
}

/// Rule 3: a wrong path gives 404 and the wait continues (§6.2).
#[test]
fn wrong_path_gives_404() {
    let outcome = classify_request(&get("/other?code=xyz&state=abc"), REDIRECT_PATH, STATE);
    assert!(matches!(outcome, RequestOutcome::WrongPath), "got {outcome:?}");
}

/// Rule 2: POST gives 405 and the wait continues (§6.2).
#[test]
fn post_gives_405() {
    let request = b"POST /oauth/callback HTTP/1.1\r\nHost: x\r\n\r\n".to_vec();
    let outcome = classify_request(&request, REDIRECT_PATH, STATE);
    assert!(matches!(outcome, RequestOutcome::NotGet), "got {outcome:?}");
}

/// Rule 4: a repeated `code` is malformed and ends the wait (§5.5, §6.2).
#[test]
fn repeated_code_is_malformed() {
    let outcome = classify_request(
        &get(&format!("/oauth/callback?code=a&code=b&state={STATE}")),
        REDIRECT_PATH,
        STATE,
    );
    assert!(
        matches!(outcome, RequestOutcome::Callback(CallbackOutcome::Malformed)),
        "got {outcome:?}"
    );
}

/// Rule 4: a repeated `state` is malformed (§5.5).
#[test]
fn repeated_state_is_malformed() {
    let outcome = classify_request(
        &get(&format!("/oauth/callback?code=a&state={STATE}&state={STATE}")),
        REDIRECT_PATH,
        STATE,
    );
    assert!(matches!(outcome, RequestOutcome::Callback(CallbackOutcome::Malformed)));
}

/// Rule 4: a repeated `error` is malformed (§5.5).
#[test]
fn repeated_error_is_malformed() {
    let outcome =
        classify_request(&get("/oauth/callback?error=x&error=y&state=abc"), REDIRECT_PATH, STATE);
    assert!(matches!(outcome, RequestOutcome::Callback(CallbackOutcome::Malformed)));
}

/// Rule 6: `error` with a matching state gives denied (§6.2).
#[test]
fn error_with_matching_state_gives_denied() {
    let outcome = classify_request(
        &get(&format!("/oauth/callback?error=access_denied&state={STATE}")),
        REDIRECT_PATH,
        STATE,
    );
    assert!(matches!(outcome, RequestOutcome::Callback(CallbackOutcome::Denied)));
}

/// Rule 5: `error` with a different state gives state mismatch (§6.2).
#[test]
fn error_with_different_state_gives_state_mismatch() {
    let outcome = classify_request(
        &get("/oauth/callback?error=access_denied&state=abc"),
        REDIRECT_PATH,
        STATE,
    );
    assert!(matches!(outcome, RequestOutcome::Callback(CallbackOutcome::StateMismatch)));
}

/// Rule 4: a missing `state` is malformed (§6.2).
#[test]
fn missing_state_is_malformed() {
    let outcome = classify_request(&get("/oauth/callback?code=xyz"), REDIRECT_PATH, STATE);
    assert!(matches!(outcome, RequestOutcome::Callback(CallbackOutcome::Malformed)));
}

/// Rule 4: missing `code` with no `error` is malformed (§6.2).
#[test]
fn missing_code_without_error_is_malformed() {
    let outcome =
        classify_request(&get(&format!("/oauth/callback?state={STATE}")), REDIRECT_PATH, STATE);
    assert!(matches!(outcome, RequestOutcome::Callback(CallbackOutcome::Malformed)));
}

/// Rule 8 with unknown parameters: they are ignored (§5.5).
#[test]
fn unknown_parameters_are_ignored() {
    let outcome = classify_request(
        &get(&format!("/oauth/callback?code=xyz&state={STATE}&scope=drive.file&foo=bar")),
        REDIRECT_PATH,
        STATE,
    );
    assert!(matches!(outcome, RequestOutcome::Callback(CallbackOutcome::Success(_))));
}

/// Rule 4: a malformed query component ends the wait as malformed (§5.6).
#[test]
fn malformed_query_component_ends_as_malformed() {
    let outcome = classify_request(
        &get(&format!("/oauth/callback?code=%G1&state={STATE}")),
        REDIRECT_PATH,
        STATE,
    );
    assert!(matches!(outcome, RequestOutcome::Callback(CallbackOutcome::Malformed)));
}

/// Rule 1: a request line of 4097 bytes exceeds the bound and gives 400;
/// the wait continues (§5.4).
#[test]
fn overlong_request_line_gives_400() {
    let long_target = format!("/{}", "a".repeat(4090));
    let request = format!("GET {long_target} HTTP/1.1\r\nHost: x\r\n\r\n").into_bytes();
    let outcome = classify_request(&request, REDIRECT_PATH, STATE);
    assert!(matches!(outcome, RequestOutcome::Malformed), "got {outcome:?}");
}

/// Rule 1: an HTTP/2 version is malformed (§5.4).
#[test]
fn http2_version_is_malformed() {
    let request = b"GET /oauth/callback HTTP/2.0\r\nHost: x\r\n\r\n".to_vec();
    let outcome = classify_request(&request, REDIRECT_PATH, STATE);
    assert!(matches!(outcome, RequestOutcome::Malformed));
}

/// Rule 1: a bare LF ends no line, so the request is malformed (§5.4).
#[test]
fn bare_lf_is_malformed() {
    let request = b"GET /oauth/callback HTTP/1.1\nHost: x\r\n\r\n".to_vec();
    let outcome = classify_request(&request, REDIRECT_PATH, STATE);
    assert!(matches!(outcome, RequestOutcome::Malformed));
}

/// Rule 1: a bare LF at the very start of the header block ends no line
/// either, so it is malformed rather than a non-GET method (§5.4).
#[test]
fn leading_bare_lf_is_malformed() {
    let request = b"\nGET /oauth/callback HTTP/1.1\r\n\r\n".to_vec();
    let outcome = classify_request(&request, REDIRECT_PATH, STATE);
    assert!(matches!(outcome, RequestOutcome::Malformed), "got {outcome:?}");
}

/// Rule 1: no blank line inside the read limit is malformed (§5.4).
#[test]
fn header_block_without_blank_line_is_malformed() {
    let request = b"GET /oauth/callback HTTP/1.1\r\nHost: x\r\nmore".to_vec();
    let outcome = classify_request(&request, REDIRECT_PATH, STATE);
    assert!(matches!(outcome, RequestOutcome::Malformed));
}

/// Rule 1: request bytes that are not valid UTF-8 are malformed (§5.4).
#[test]
fn non_utf8_request_is_malformed() {
    let mut request = get("/oauth/callback?code=x&state=abc");
    if let Some(byte) = request.get_mut(10) {
        *byte = 0xFF;
    }
    let outcome = classify_request(&request, REDIRECT_PATH, STATE);
    assert!(matches!(outcome, RequestOutcome::Malformed), "got {outcome:?}");
}

/// Rule 1: a blank line beyond the whole-request read limit is malformed
/// (§5.4).
#[test]
fn blank_line_beyond_read_limit_is_malformed() {
    let junk = vec![b'a'; 8200];
    let request = "GET /oauth/callback HTTP/1.1\r\nX: "
        .to_owned()
        .into_bytes()
        .into_iter()
        .chain(junk)
        .chain(b"\r\n\r\n".to_vec())
        .collect::<Vec<u8>>();
    assert!(request.len() > 8192);
    let outcome = classify_request(&request, REDIRECT_PATH, STATE);
    assert!(matches!(outcome, RequestOutcome::Malformed), "got {outcome:?}");
}

/// Rule 1: exactly at the read limit, with the blank line inside, the
/// request still classifies by its line (§5.4).
#[test]
fn blank_line_inside_read_limit_classifies() {
    let junk_len = 8000;
    let junk = vec![b'a'; junk_len];
    let request = "GET /oauth/callback HTTP/1.1\r\nX: "
        .to_owned()
        .into_bytes()
        .into_iter()
        .chain(junk)
        .chain(b"\r\n\r\n".to_vec())
        .collect::<Vec<u8>>();
    assert!(request.len() <= 8192);
    // The path matches, so the callback rules apply: no query is rule 4
    // malformed and ends the wait with the failure page (§6.2).
    let outcome = classify_request(&request, REDIRECT_PATH, STATE);
    assert!(matches!(outcome, RequestOutcome::Callback(CallbackOutcome::Malformed)));
}

/// HTTP/1.0 is accepted like HTTP/1.1 (§5.4).
#[test]
fn http_1_0_is_accepted() {
    let request = format!("GET /oauth/callback?code=x&state={STATE} HTTP/1.0\r\n\r\n").into_bytes();
    let outcome = classify_request(&request, REDIRECT_PATH, STATE);
    assert!(matches!(outcome, RequestOutcome::Callback(CallbackOutcome::Success(_))));
}

/// A `+` in the state is decoded before comparison (§5.5, §5.6).
#[test]
fn decoded_state_is_compared() {
    let outcome = classify_request(
        &get("/oauth/callback?code=x&state=my%2Bstate"),
        REDIRECT_PATH,
        "my+state",
    );
    assert!(matches!(outcome, RequestOutcome::Callback(CallbackOutcome::Success(_))));
}

/// A parameter without `=` has an empty value (§5.5).
#[test]
fn parameter_without_equals_has_empty_value() {
    let outcome = classify_request(
        &get(&format!("/oauth/callback?code&state={STATE}")),
        REDIRECT_PATH,
        STATE,
    );
    match outcome {
        RequestOutcome::Callback(CallbackOutcome::Success(code)) => {
            assert_eq!(code.len(), 0);
        }
        other => panic!("expected success with empty code, got {other:?}"),
    }
}

/// The classification is pure: same input, same outcome (§4.4).
#[test]
fn classification_is_pure() {
    let request = get(&format!("/oauth/callback?code=x&state={STATE}"));
    let a = classify_request(&request, REDIRECT_PATH, STATE);
    let b = classify_request(&request, REDIRECT_PATH, STATE);
    assert_eq!(format!("{a:?}"), format!("{b:?}"));
}

//! Request classification for the one redirect (specs/unifs-oauth-kit.md
//! §4.4, §5.4, §5.5, §6.2).
//!
//! Pure decision; no I/O. Rules are applied in the order of §6.2 and the
//! first matching rule decides. No response contains a value from the
//! request, and no request bytes are kept after classification.

use crate::query::decode_form_component;
use crate::secret::SecretValue;
use crate::state::states_match;

/// Whole-request read limit: request line and headers up to the blank line
/// (§5.4).
pub(crate) const REQUEST_MAX: usize = 8192;

/// Request-line limit including the CRLF (§5.4).
pub(crate) const REQUEST_LINE_MAX: usize = 4096;

/// Outcome of classifying one request (§6.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestOutcome {
    /// Rule 1: malformed request line or header block, or a bound exceeded.
    /// Answer 400 empty; the wait continues.
    Malformed,
    /// Rule 2: method is not GET. Answer 405; the wait continues.
    NotGet,
    /// Rule 3: path does not equal the redirect path. Answer 404; the wait
    /// continues.
    WrongPath,
    /// Rules 4 to 8: the request is a callback on the redirect path and ends
    /// the wait.
    Callback(CallbackOutcome),
}

/// How a callback ends the wait (§6.2 rules 4 to 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallbackOutcome {
    /// Rule 4: query malformed, `code` missing without `error`, or `state`
    /// missing. Answer 400 failure page; end with `oauth.redirect.malformed`.
    Malformed,
    /// Rule 6: `error` present and state matches. Answer 400 failure page;
    /// end with `oauth.redirect.denied`.
    Denied,
    /// Rule 5 or 7: state differs from the expected state. Answer 400
    /// failure page; end with `oauth.redirect.state_mismatch`.
    StateMismatch,
    /// Rule 8: state matches and `code` is present. Answer 200 success page;
    /// end with the code.
    Success(SecretValue),
}

/// Classifies one request (§4.4). The bytes are the request line and header
/// block up to the blank line, as the read limit of §5.4 produced them.
///
/// The request must be UTF-8; bytes that are not valid UTF-8 are rule-1
/// malformed, because no valid callback carries them.
pub fn classify_request(
    request: &[u8],
    redirect_path: &str,
    expected_state: &str,
) -> RequestOutcome {
    let Ok(text) = std::str::from_utf8(request) else {
        return RequestOutcome::Malformed;
    };
    // Rule 1: the header block must end within the read limit (§5.4).
    let Some((block, _rest)) = text.split_once("\r\n\r\n") else {
        return RequestOutcome::Malformed;
    };
    if block.len() + 4 > REQUEST_MAX {
        return RequestOutcome::Malformed;
    }
    // Rule 1: a bare LF ends no line (§5.4).
    if has_bare_lf(block) {
        return RequestOutcome::Malformed;
    }
    // Rule 1: the request line must be CRLF-terminated, by a header break
    // or by the blank line itself (§5.4).
    let (line, _headers) = block.split_once("\r\n").unwrap_or((block, ""));
    // Rule 1: the request line is at most 4096 bytes including the CRLF.
    if line.len() + 2 > REQUEST_LINE_MAX {
        return RequestOutcome::Malformed;
    }
    // Rule 1: exactly method, target and version (§5.4).
    let mut parts = line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return RequestOutcome::Malformed;
    };
    // Rule 1: only HTTP/1.0 and HTTP/1.1 are accepted (§5.4).
    if version != "HTTP/1.0" && version != "HTTP/1.1" {
        return RequestOutcome::Malformed;
    }
    // Rule 2: method is not GET (§6.2).
    if method != "GET" {
        return RequestOutcome::NotGet;
    }
    // Rule 3: the path must equal the redirect path (§6.2). The path is
    // compared as-is; only query names and values are decoded (§5.6).
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != redirect_path {
        return RequestOutcome::WrongPath;
    }
    // Rules 4 to 8 on the redirect path.
    match classify_callback(query, expected_state) {
        Some(outcome) => RequestOutcome::Callback(outcome),
        None => RequestOutcome::Callback(CallbackOutcome::Malformed),
    }
}

/// Applies §6.2 rules 4 to 8 to the raw query. `None` means rule 4: the
/// query is malformed, or `code` is missing without `error`, or `state`
/// is missing.
fn classify_callback(query: &str, expected_state: &str) -> Option<CallbackOutcome> {
    // The code and the received state are secrets: they are wiped on drop,
    // including on the mismatch and denial paths (§9).
    let mut code: Option<SecretValue> = None;
    let mut state: Option<SecretValue> = None;
    let mut error_present = false;
    for pair in query.split('&') {
        let (name_raw, value_raw) = pair.split_once('=').unwrap_or((pair, ""));
        let name = decode_form_component(name_raw).ok()?;
        let value = decode_form_component(value_raw).ok()?;
        match name.as_str() {
            "code" if code.is_some() => return None,
            "code" => code = Some(SecretValue::from_bytes(value.into_bytes())),
            "state" if state.is_some() => return None,
            "state" => state = Some(SecretValue::from_bytes(value.into_bytes())),
            // The provider error value is decoded only for the malformed
            // query rule, then wiped: its text is never kept or shown
            // (§5.5, §9).
            "error" if error_present => return None,
            "error" => {
                drop(SecretValue::from_bytes(value.into_bytes()));
                error_present = true;
            }
            _ => {}
        }
    }
    // Rule 4: `state` is missing.
    let received_state = state?;
    // The decoded state is UTF-8 by construction; a value that is not UTF-8
    // could never match, and empty never matches (§4.2).
    let received_text = std::str::from_utf8(received_state.bytes()).unwrap_or("");
    // A state check always comes before any use of `code` (§6.2).
    if error_present {
        // Rules 5 and 6: a denial is a callback only when its state matches.
        if states_match(expected_state, received_text) {
            Some(CallbackOutcome::Denied)
        } else {
            Some(CallbackOutcome::StateMismatch)
        }
    } else {
        // Rule 4: `code` is missing when `error` is absent.
        let code_value = code?;
        // Rule 8.
        if states_match(expected_state, received_text) {
            Some(CallbackOutcome::Success(code_value))
        } else {
            // Rule 7.
            Some(CallbackOutcome::StateMismatch)
        }
    }
}

/// True when the block contains an LF that no CR precedes (§5.4).
fn has_bare_lf(block: &str) -> bool {
    let mut previous = 0_u8;
    for byte in block.as_bytes() {
        if *byte == b'\n' && previous != b'\r' {
            return true;
        }
        previous = *byte;
    }
    false
}

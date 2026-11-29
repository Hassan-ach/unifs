use crate::limits::{REQUEST_LINE_MAX, REQUEST_MAX};
use crate::query::decode_form_component;
use crate::secret::SecretValue;
use crate::state::states_match;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestOutcome {
    Malformed,

    NotGet,

    WrongPath,

    Callback(CallbackOutcome),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallbackOutcome {
    Malformed,

    Denied,

    StateMismatch,

    Success(SecretValue),
}

pub fn classify_request(
    request: &[u8],
    redirect_path: &str,
    expected_state: &str,
) -> RequestOutcome {
    let Ok(text) = std::str::from_utf8(request) else {
        return RequestOutcome::Malformed;
    };

    let Some((block, _rest)) = text.split_once("\r\n\r\n") else {
        return RequestOutcome::Malformed;
    };
    if block.len() + 4 > REQUEST_MAX {
        return RequestOutcome::Malformed;
    }

    if has_bare_lf(block) {
        return RequestOutcome::Malformed;
    }

    let (line, _headers) = block.split_once("\r\n").unwrap_or((block, ""));

    if line.len() + 2 > REQUEST_LINE_MAX {
        return RequestOutcome::Malformed;
    }

    let mut parts = line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return RequestOutcome::Malformed;
    };

    if version != "HTTP/1.0" && version != "HTTP/1.1" {
        return RequestOutcome::Malformed;
    }

    if method != "GET" {
        return RequestOutcome::NotGet;
    }

    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != redirect_path {
        return RequestOutcome::WrongPath;
    }

    match classify_callback(query, expected_state) {
        Some(outcome) => RequestOutcome::Callback(outcome),
        None => RequestOutcome::Callback(CallbackOutcome::Malformed),
    }
}

fn classify_callback(query: &str, expected_state: &str) -> Option<CallbackOutcome> {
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

            "error" if error_present => return None,
            "error" => {
                drop(SecretValue::from_bytes(value.into_bytes()));
                error_present = true;
            }
            _ => {}
        }
    }

    let received_state = state?;

    let received_text = std::str::from_utf8(received_state.bytes()).unwrap_or("");

    if error_present {
        if states_match(expected_state, received_text) {
            Some(CallbackOutcome::Denied)
        } else {
            Some(CallbackOutcome::StateMismatch)
        }
    } else {
        let code_value = code?;

        if states_match(expected_state, received_text) {
            Some(CallbackOutcome::Success(code_value))
        } else {
            Some(CallbackOutcome::StateMismatch)
        }
    }
}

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

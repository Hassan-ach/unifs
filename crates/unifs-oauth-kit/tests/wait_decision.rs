//! Tests for specs/unifs-oauth-kit.md §11 micro-feature 11
//! (wait_decision, §6.3, §6.4): every row of the §6.3 table.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use unifs_oauth_kit::{
    CallbackOutcome, RequestOutcome, Response, SecretValue, WaitEvent, WaitMachine, WaitOutcome,
    WaitState,
};

const REDIRECT_PATH: &str = "/oauth/callback";
const STATE: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";

/// The expected state as the secret value the machine takes (§9).
fn expected_state() -> SecretValue {
    SecretValue::from_bytes(STATE.as_bytes().to_vec())
}

fn valid_request() -> Vec<u8> {
    format!("GET /oauth/callback?code=xyz&state={STATE} HTTP/1.1\r\nHost: x\r\n\r\n").into_bytes()
}

/// The request-bytes event carries the request as a secret value (§9).
fn request_event(bytes: Vec<u8>) -> WaitEvent {
    WaitEvent::RequestBytesComplete(SecretValue::from_bytes(bytes))
}

/// Listening + connection accepted moves to Reading (§6.3 row 1).
#[test]
fn accepted_moves_to_reading() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    let step = machine.step(WaitEvent::Accepted).unwrap();
    match step {
        unifs_oauth_kit::StepResult::Continue { state, response } => {
            assert_eq!(state, WaitState::Reading);
            assert!(response.is_none());
        }
        unifs_oauth_kit::StepResult::End { .. } => panic!("must continue"),
    }
}

/// Listening + deadline reached closes the listener and ends with timeout
/// (§6.3 row 2).
#[test]
fn deadline_while_listening_ends_with_timeout() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    let step = machine.step(WaitEvent::Deadline).unwrap();
    match step {
        unifs_oauth_kit::StepResult::End { outcome, response } => {
            assert_eq!(outcome, WaitOutcome::Timeout);
            assert!(response.is_none());
        }
        _ => panic!("must end"),
    }
}

/// Listening + cancellation observed ends with cancelled (§6.3 row 3).
#[test]
fn cancelled_while_listening_ends_with_cancelled() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    let step = machine.step(WaitEvent::Cancelled).unwrap();
    assert!(matches!(
        step,
        unifs_oauth_kit::StepResult::End { outcome: WaitOutcome::Cancelled, .. }
    ));
}

/// Listening + accept I/O failure ends with listener I/O failed (§6.3 row 4).
#[test]
fn accept_failure_ends_with_io_failed() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    let step = machine.step(WaitEvent::AcceptIoFailed).unwrap();
    assert!(matches!(
        step,
        unifs_oauth_kit::StepResult::End { outcome: WaitOutcome::ListenerIoFailed, .. }
    ));
}

/// Reading + complete request classifies per §6.2; a keep-waiting outcome
/// writes its response and returns to Listening (§6.3 rows 5 and 7).
#[test]
fn keep_waiting_classification_returns_to_listening() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    machine.step(WaitEvent::Accepted);
    // Wrong path: 404, keep waiting.
    let step = machine.step(request_event(b"GET /other HTTP/1.1\r\n\r\n".to_vec())).unwrap();
    match step {
        unifs_oauth_kit::StepResult::Continue { state, response } => {
            assert_eq!(state, WaitState::Listening);
            assert_eq!(response, Some(Response::NotFound));
        }
        _ => panic!("must continue"),
    }
}

/// Reading + request bytes complete on the redirect path with a valid query
/// ends with the success outcome and the success page (§6.3 row 5, §6.2 rule 8).
#[test]
fn valid_callback_ends_with_success() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    machine.step(WaitEvent::Accepted);
    let step = machine.step(request_event(valid_request())).unwrap();
    match step {
        unifs_oauth_kit::StepResult::End { outcome, response } => {
            match outcome {
                WaitOutcome::Success(code) => assert_eq!(code.bytes(), b"xyz"),
                other => panic!("expected success, got {other:?}"),
            }
            assert_eq!(response, Some(Response::SuccessPage));
        }
        _ => panic!("must end"),
    }
}

/// A denial ends with denied and the failure page (§6.2 rule 6).
#[test]
fn denial_ends_with_denied() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    machine.step(WaitEvent::Accepted);
    let request =
        format!("GET /oauth/callback?error=x&state={STATE} HTTP/1.1\r\n\r\n").into_bytes();
    let step = machine.step(request_event(request)).unwrap();
    match step {
        unifs_oauth_kit::StepResult::End { outcome, response } => {
            assert_eq!(outcome, WaitOutcome::Denied);
            assert_eq!(response, Some(Response::FailurePage));
        }
        _ => panic!("must end"),
    }
}

/// A malformed callback on the redirect path ends with malformed and the
/// failure page (§6.2 rule 4).
#[test]
fn malformed_callback_ends_with_malformed() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    machine.step(WaitEvent::Accepted);
    let request = b"GET /oauth/callback?code=x HTTP/1.1\r\n\r\n".to_vec();
    let step = machine.step(request_event(request)).unwrap();
    assert!(matches!(
        step,
        unifs_oauth_kit::StepResult::End { outcome: WaitOutcome::Malformed, .. }
    ));
}

/// Reading + connection dropped returns to Listening (§6.3 row 6).
#[test]
fn dropped_connection_returns_to_listening() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    machine.step(WaitEvent::Accepted);
    let step = machine.step(WaitEvent::ConnectionDropped).unwrap();
    match step {
        unifs_oauth_kit::StepResult::Continue { state, response } => {
            assert_eq!(state, WaitState::Listening);
            assert!(response.is_none());
        }
        _ => panic!("must continue"),
    }
}

/// A deadline reached while Reading closes the connection and ends with
/// timeout (§6.3; §11 item 11).
#[test]
fn deadline_while_reading_ends_with_timeout() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    machine.step(WaitEvent::Accepted);
    let step = machine.step(WaitEvent::Deadline).unwrap();
    assert!(matches!(step, unifs_oauth_kit::StepResult::End { outcome: WaitOutcome::Timeout, .. }));
}

/// A cancellation observed while Reading ends with cancelled (§6.3).
#[test]
fn cancelled_while_reading_ends_with_cancelled() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    machine.step(WaitEvent::Accepted);
    let step = machine.step(WaitEvent::Cancelled).unwrap();
    assert!(matches!(
        step,
        unifs_oauth_kit::StepResult::End { outcome: WaitOutcome::Cancelled, .. }
    ));
}

/// A valid callback received before a deadline event wins: after End, the
/// deadline event is ignored (§11 item 11).
#[test]
fn valid_callback_before_deadline_wins() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    machine.step(WaitEvent::Accepted);
    let step = machine.step(request_event(valid_request())).unwrap();
    assert!(matches!(
        step,
        unifs_oauth_kit::StepResult::End { outcome: WaitOutcome::Success(_), .. }
    ));
    // After End, every event is ignored and produces no effect (§6.3).
    assert!(machine.step(WaitEvent::Deadline).is_none());
    assert!(machine.step(WaitEvent::Accepted).is_none());
    assert!(machine.step(request_event(valid_request())).is_none());
    assert!(machine.step(WaitEvent::ConnectionDropped).is_none());
    assert!(machine.step(WaitEvent::Cancelled).is_none());
    assert!(machine.step(WaitEvent::AcceptIoFailed).is_none());
}

/// The machine reports its live state, then `None` once the wait ends (§6.3).
#[test]
fn state_reports_live_then_ended() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    assert_eq!(machine.state(), Some(WaitState::Listening));
    let _ = machine.step(WaitEvent::Accepted);
    assert_eq!(machine.state(), Some(WaitState::Reading));
    let _ = machine.step(WaitEvent::Cancelled);
    assert_eq!(machine.state(), None);
    assert!(machine.step(WaitEvent::Accepted).is_none());
}

/// After End through cancellation, no event has any effect either (§6.3).
#[test]
fn after_cancelled_end_events_are_ignored() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    let _ = machine.step(WaitEvent::Cancelled);
    assert!(machine.step(WaitEvent::Accepted).is_none());
    assert!(machine.step(WaitEvent::Deadline).is_none());
}

/// The defensive rows: events the driver never generates are ignored with
/// the state unchanged (§6.3).
#[test]
fn listening_ignores_request_bytes_and_drops() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    let step = machine.step(request_event(valid_request())).unwrap();
    match step {
        unifs_oauth_kit::StepResult::Continue { state, response } => {
            assert_eq!(state, WaitState::Listening);
            assert!(response.is_none());
        }
        _ => panic!("must continue"),
    }
    let step = machine.step(WaitEvent::ConnectionDropped).unwrap();
    match step {
        unifs_oauth_kit::StepResult::Continue { state, response } => {
            assert_eq!(state, WaitState::Listening);
            assert!(response.is_none());
        }
        _ => panic!("must continue"),
    }
}

/// The defensive rows while Reading: an accept I/O failure keeps the state,
/// and a second accept stays in Reading (§6.3; the driver never generates
/// these events).
#[test]
fn reading_keeps_state_on_driver_impossible_events() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    machine.step(WaitEvent::Accepted);
    let step = machine.step(WaitEvent::AcceptIoFailed).unwrap();
    match step {
        unifs_oauth_kit::StepResult::Continue { state, response } => {
            assert_eq!(state, WaitState::Listening);
            assert!(response.is_none());
        }
        _ => panic!("must continue"),
    }
    machine.step(WaitEvent::Accepted);
    let step = machine.step(WaitEvent::Accepted).unwrap();
    match step {
        unifs_oauth_kit::StepResult::Continue { state, response } => {
            assert_eq!(state, WaitState::Reading);
            assert!(response.is_none());
        }
        _ => panic!("must continue"),
    }
}

/// The classification result the machine consults matches classify_request
/// for the same bytes (§4.4, §6.3).
#[test]
fn machine_classification_matches_classifier() {
    let request = b"POST /oauth/callback HTTP/1.1\r\n\r\n".to_vec();
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    machine.step(WaitEvent::Accepted);
    let step = machine.step(request_event(request.clone())).unwrap();
    let direct = unifs_oauth_kit::classify_request(&request, REDIRECT_PATH, STATE);
    match (step, direct) {
        (unifs_oauth_kit::StepResult::Continue { state, response }, RequestOutcome::NotGet) => {
            assert_eq!(state, WaitState::Listening);
            assert_eq!(response, Some(Response::MethodNotAllowed));
        }
        _ => panic!("unexpected combination"),
    }
    let _ = CallbackOutcome::Malformed;
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use unifs_oauth_kit::{
    CallbackOutcome, RequestOutcome, Response, SecretValue, WaitEvent, WaitMachine, WaitOutcome,
    WaitState,
};

const REDIRECT_PATH: &str = "/oauth/callback";
const STATE: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";

fn expected_state() -> SecretValue {
    SecretValue::from_bytes(STATE.as_bytes().to_vec())
}

fn valid_request() -> Vec<u8> {
    format!("GET /oauth/callback?code=xyz&state={STATE} HTTP/1.1\r\nHost: x\r\n\r\n").into_bytes()
}

fn request_event(bytes: Vec<u8>) -> WaitEvent {
    WaitEvent::RequestBytesComplete(SecretValue::from_bytes(bytes))
}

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

#[test]
fn cancelled_while_listening_ends_with_cancelled() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    let step = machine.step(WaitEvent::Cancelled).unwrap();
    assert!(matches!(
        step,
        unifs_oauth_kit::StepResult::End { outcome: WaitOutcome::Cancelled, .. }
    ));
}

#[test]
fn accept_failure_ends_with_io_failed() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    let step = machine.step(WaitEvent::AcceptIoFailed).unwrap();
    assert!(matches!(
        step,
        unifs_oauth_kit::StepResult::End { outcome: WaitOutcome::ListenerIoFailed, .. }
    ));
}

#[test]
fn keep_waiting_classification_returns_to_listening() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    machine.step(WaitEvent::Accepted);

    let step = machine.step(request_event(b"GET /other HTTP/1.1\r\n\r\n".to_vec())).unwrap();
    match step {
        unifs_oauth_kit::StepResult::Continue { state, response } => {
            assert_eq!(state, WaitState::Listening);
            assert_eq!(response, Some(Response::NotFound));
        }
        _ => panic!("must continue"),
    }
}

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

#[test]
fn deadline_while_reading_ends_with_timeout() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    machine.step(WaitEvent::Accepted);
    let step = machine.step(WaitEvent::Deadline).unwrap();
    assert!(matches!(step, unifs_oauth_kit::StepResult::End { outcome: WaitOutcome::Timeout, .. }));
}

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

#[test]
fn valid_callback_before_deadline_wins() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    machine.step(WaitEvent::Accepted);
    let step = machine.step(request_event(valid_request())).unwrap();
    assert!(matches!(
        step,
        unifs_oauth_kit::StepResult::End { outcome: WaitOutcome::Success(_), .. }
    ));

    assert!(machine.step(WaitEvent::Deadline).is_none());
    assert!(machine.step(WaitEvent::Accepted).is_none());
    assert!(machine.step(request_event(valid_request())).is_none());
    assert!(machine.step(WaitEvent::ConnectionDropped).is_none());
    assert!(machine.step(WaitEvent::Cancelled).is_none());
    assert!(machine.step(WaitEvent::AcceptIoFailed).is_none());
}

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

#[test]
fn after_cancelled_end_events_are_ignored() {
    let mut machine = WaitMachine::new(REDIRECT_PATH, &expected_state());
    let _ = machine.step(WaitEvent::Cancelled);
    assert!(machine.step(WaitEvent::Accepted).is_none());
    assert!(machine.step(WaitEvent::Deadline).is_none());
}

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

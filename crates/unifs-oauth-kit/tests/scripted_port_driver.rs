//! Tests for specs/unifs-oauth-kit.md §11 micro-feature 12
//! (scripted_port_driver, §4.3, §4.6, §6.1): the driver loop over a
//! scripted fake port and a fixed clock.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::num::NonZeroU16;
use std::rc::Rc;

use unifs_oauth_kit::{
    await_callback, begin_loopback, Accepted, LoopbackPort, ReadOutcome, ResponseWritten,
    SecretValue,
};
use unifs_support::{validate_timestamp, Clock};
use unifs_types::Timestamp;

const REDIRECT_PATH: &str = "/oauth/callback";
const STATE: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CONSENT_MS: u64 = 300_000;

/// The expected state as the secret value the driver takes (§9).
fn expected_state() -> SecretValue {
    SecretValue::from_bytes(STATE.as_bytes().to_vec())
}

struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> Result<Timestamp, unifs_support::Error> {
        validate_timestamp(1_700_000_000_000)
    }
}

fn no_cancel() -> bool {
    false
}

/// One scripted step of the fake port (§12).
enum ScriptStep {
    AcceptConnection,
    AcceptDeadline,
    AcceptCancelled,
    AcceptIoFailed,
    Read(Vec<u8>),
    ReadDropped,
    Write(ResponseWritten),
}

/// A scripted loopback port: each port operation pops the next step and
/// records the call (§12).
struct ScriptedPort {
    port_number: NonZeroU16,
    steps: VecDeque<ScriptStep>,
    listener_open: bool,
    connection_open: bool,
    /// Shared so a test can inspect the calls after the session took the
    /// port. An extra call would show up here (§6.3, §11 item 12).
    calls: Rc<RefCell<Vec<&'static str>>>,
}

impl ScriptedPort {
    fn new(port_number: u16, steps: Vec<ScriptStep>) -> Self {
        Self {
            port_number: NonZeroU16::new(port_number).unwrap(),
            steps: VecDeque::from(steps),
            listener_open: false,
            connection_open: false,
            calls: Rc::new(RefCell::new(Vec::new())),
        }
    }

    /// The shared call log, captured before the port moves into the session.
    fn calls(&self) -> Rc<RefCell<Vec<&'static str>>> {
        Rc::clone(&self.calls)
    }

    fn record(&self, what: &'static str) {
        self.calls.borrow_mut().push(what);
    }

    fn next(&mut self, what: &'static str) -> ScriptStep {
        self.record(what);
        self.steps.pop_front().unwrap_or_else(|| panic!("script exhausted at {what}"))
    }
}

impl LoopbackPort for ScriptedPort {
    fn bind_loopback(&mut self) -> Result<NonZeroU16, unifs_oauth_kit::Error> {
        self.record("bind");
        self.listener_open = true;
        Ok(self.port_number)
    }

    fn accept_until(
        &mut self,
        _deadline: Timestamp,
        _cancel: &mut dyn FnMut() -> bool,
    ) -> Accepted {
        match self.next("accept") {
            ScriptStep::AcceptConnection => {
                self.connection_open = true;
                Accepted::Connection
            }
            ScriptStep::AcceptDeadline => Accepted::Deadline,
            ScriptStep::AcceptCancelled => Accepted::Cancelled,
            ScriptStep::AcceptIoFailed => Accepted::IoFailed,
            _ => panic!("script mismatch: accept"),
        }
    }

    fn read_request(
        &mut self,
        _deadline: Timestamp,
        _cancel: &mut dyn FnMut() -> bool,
    ) -> ReadOutcome {
        match self.next("read") {
            ScriptStep::Read(bytes) => ReadOutcome::Complete(SecretValue::from_bytes(bytes)),
            ScriptStep::ReadDropped => {
                self.connection_open = false;
                ReadOutcome::Dropped
            }
            _ => panic!("script mismatch: read"),
        }
    }

    fn write_response(&mut self, _bytes: &[u8]) -> ResponseWritten {
        match self.next("write") {
            ScriptStep::Write(result) => {
                self.connection_open = false;
                result
            }
            _ => panic!("script mismatch: write"),
        }
    }

    fn close_connection(&mut self) {
        self.record("close_connection");
        self.connection_open = false;
    }

    fn close_listener(&mut self) {
        self.record("close_listener");
        self.listener_open = false;
    }
}

/// Success returns the code (§11 item 12).
#[test]
fn success_returns_the_code() {
    let request =
        format!("GET /oauth/callback?code=xyz&state={STATE} HTTP/1.1\r\n\r\n").into_bytes();
    let port = ScriptedPort::new(
        49_152,
        vec![
            ScriptStep::AcceptConnection,
            ScriptStep::Read(request),
            ScriptStep::Write(ResponseWritten::Sent),
        ],
    );
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(port)).unwrap();
    let code = await_callback(session, &expected_state(), CONSENT_MS, &mut no_cancel, &FixedClock)
        .unwrap();
    assert_eq!(code.bytes(), b"xyz");
}

/// A wrong path followed by a valid callback succeeds (§11 item 12).
#[test]
fn wrong_path_then_valid_callback_succeeds() {
    let wrong = b"GET /other HTTP/1.1\r\n\r\n".to_vec();
    let valid = format!("GET /oauth/callback?code=abc&state={STATE} HTTP/1.1\r\n\r\n").into_bytes();
    let port = ScriptedPort::new(
        49_152,
        vec![
            ScriptStep::AcceptConnection,
            ScriptStep::Read(wrong),
            ScriptStep::Write(ResponseWritten::Sent),
            ScriptStep::AcceptConnection,
            ScriptStep::Read(valid),
            ScriptStep::Write(ResponseWritten::Sent),
        ],
    );
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(port)).unwrap();
    let code = await_callback(session, &expected_state(), CONSENT_MS, &mut no_cancel, &FixedClock)
        .unwrap();
    assert_eq!(code.bytes(), b"abc");
}

/// A denial returns denied, writes the failure page and closes the
/// listener (§11 item 12).
#[test]
fn denial_returns_denied_and_closes_port() {
    let denial = format!("GET /oauth/callback?error=x&state={STATE} HTTP/1.1\r\n\r\n").into_bytes();
    let port = ScriptedPort::new(
        49_152,
        vec![
            ScriptStep::AcceptConnection,
            ScriptStep::Read(denial),
            ScriptStep::Write(ResponseWritten::Sent),
        ],
    );
    let calls = port.calls();
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(port)).unwrap();
    let err = await_callback(session, &expected_state(), CONSENT_MS, &mut no_cancel, &FixedClock)
        .unwrap_err();
    assert_eq!(err.code(), "oauth.redirect.denied");
    assert_eq!(
        *calls.borrow(),
        vec!["bind", "accept", "read", "write", "close_listener"],
        "the failure page is written and the listener is closed"
    );
}

/// A state mismatch returns the integrity error (§6.2 rule 7).
#[test]
fn state_mismatch_returns_integrity_error() {
    let request = b"GET /oauth/callback?code=xyz&state=wrong HTTP/1.1\r\n\r\n".to_vec();
    let port = ScriptedPort::new(
        49_152,
        vec![
            ScriptStep::AcceptConnection,
            ScriptStep::Read(request),
            ScriptStep::Write(ResponseWritten::Sent),
        ],
    );
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(port)).unwrap();
    let err = await_callback(session, &expected_state(), CONSENT_MS, &mut no_cancel, &FixedClock)
        .unwrap_err();
    assert_eq!(err.code(), "oauth.redirect.state_mismatch");
}

/// The port is never called after End: leftover steps are never consumed
/// (§6.3, §11 item 12).
#[test]
fn port_never_called_after_end() {
    let denial = format!("GET /oauth/callback?error=x&state={STATE} HTTP/1.1\r\n\r\n").into_bytes();
    let port = ScriptedPort::new(
        49_152,
        vec![
            ScriptStep::AcceptConnection,
            ScriptStep::Read(denial),
            ScriptStep::Write(ResponseWritten::Sent),
            ScriptStep::AcceptConnection,
            ScriptStep::Read(b"GET /x HTTP/1.1\r\n\r\n".to_vec()),
        ],
    );
    let calls = port.calls();
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(port)).unwrap();
    let err = await_callback(session, &expected_state(), CONSENT_MS, &mut no_cancel, &FixedClock)
        .unwrap_err();
    assert_eq!(err.code(), "oauth.redirect.denied");
    // The steps after End stayed in the script: exactly one accept, one
    // read and one write happened, then the listener closed.
    assert_eq!(
        *calls.borrow(),
        vec!["bind", "accept", "read", "write", "close_listener"],
        "the port was called after End"
    );
}

/// A write failure after success still returns the code (§6.3, §11 item 12).
#[test]
fn write_failure_after_success_still_returns_code() {
    let request =
        format!("GET /oauth/callback?code=abc&state={STATE} HTTP/1.1\r\n\r\n").into_bytes();
    let port = ScriptedPort::new(
        49_152,
        vec![
            ScriptStep::AcceptConnection,
            ScriptStep::Read(request),
            ScriptStep::Write(ResponseWritten::Failed),
        ],
    );
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(port)).unwrap();
    let code = await_callback(session, &expected_state(), CONSENT_MS, &mut no_cancel, &FixedClock)
        .unwrap();
    assert_eq!(code.bytes(), b"abc");
}

/// The redirect URI uses the bound port and the validated path (§4.3, §5.3).
#[test]
fn redirect_uri_uses_bound_port() {
    let port = ScriptedPort::new(54_321, vec![]);
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(port)).unwrap();
    assert_eq!(session.redirect_uri(), "http://127.0.0.1:54321/oauth/callback");
}

/// A dropped connection keeps the wait alive: the next accept is polled
/// (§6.3 row 6).
#[test]
fn dropped_connection_keeps_waiting() {
    let valid = format!("GET /oauth/callback?code=abc&state={STATE} HTTP/1.1\r\n\r\n").into_bytes();
    let port = ScriptedPort::new(
        49_152,
        vec![
            ScriptStep::AcceptConnection,
            ScriptStep::ReadDropped,
            ScriptStep::AcceptConnection,
            ScriptStep::Read(valid),
            ScriptStep::Write(ResponseWritten::Sent),
        ],
    );
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(port)).unwrap();
    let code = await_callback(session, &expected_state(), CONSENT_MS, &mut no_cancel, &FixedClock)
        .unwrap();
    assert_eq!(code.bytes(), b"abc");
}

/// An accept I/O failure ends the wait as transient (§6.3 row 4).
#[test]
fn accept_io_failure_is_transient() {
    let port = ScriptedPort::new(49_152, vec![ScriptStep::AcceptIoFailed]);
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(port)).unwrap();
    let err = await_callback(session, &expected_state(), CONSENT_MS, &mut no_cancel, &FixedClock)
        .unwrap_err();
    assert_eq!(err.code(), "oauth.listener.io_failed");
}

/// Cancellation reported by the port while listening ends with cancelled
/// and closes the listener (§6.3 row 3; §6.4).
#[test]
fn port_reported_cancellation_ends_with_cancelled() {
    let port = ScriptedPort::new(49_152, vec![ScriptStep::AcceptCancelled]);
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(port)).unwrap();
    let err = await_callback(session, &expected_state(), CONSENT_MS, &mut no_cancel, &FixedClock)
        .unwrap_err();
    assert_eq!(err.code(), "oauth.wait.cancelled");
}

/// A deadline reached with no connection ends with timeout (§6.3 row 2).
#[test]
fn deadline_without_connection_is_timeout() {
    let port = ScriptedPort::new(49_152, vec![ScriptStep::AcceptDeadline]);
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(port)).unwrap();
    let err = await_callback(session, &expected_state(), CONSENT_MS, &mut no_cancel, &FixedClock)
        .unwrap_err();
    assert_eq!(err.code(), "oauth.wait.timeout");
}

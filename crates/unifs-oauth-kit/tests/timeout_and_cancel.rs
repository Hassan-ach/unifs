//! Tests for specs/unifs-oauth-kit.md §11 micro-feature 13
//! (timeout_and_cancel, §6.4, §8).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::num::NonZeroU16;
use std::rc::Rc;

use unifs_oauth_kit::{
    await_callback, begin_loopback, validate_cancel_poll_interval, Accepted, LoopbackPort,
    ReadOutcome, ResponseWritten, SecretValue, CANCEL_POLL_INTERVAL_DEFAULT_MS,
    CANCEL_POLL_INTERVAL_MAX_MS, CANCEL_POLL_INTERVAL_MIN_MS, CONSENT_TIMEOUT_DEFAULT_MS,
    CONSENT_TIMEOUT_MAX_MS, CONSENT_TIMEOUT_MIN_MS,
};
use unifs_support::{validate_timestamp, Clock};
use unifs_types::Timestamp;

const REDIRECT_PATH: &str = "/oauth/callback";
const STATE: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";

/// The expected state as the secret value the driver takes (§9).
fn expected_state() -> SecretValue {
    SecretValue::from_bytes(STATE.as_bytes().to_vec())
}

/// Clock at the very edge of the supported UTC range (§6.4).
struct MaxClock;

impl Clock for MaxClock {
    fn now(&self) -> Result<Timestamp, unifs_support::Error> {
        validate_timestamp(32_503_680_000_000)
    }
}

struct NormalClock;

impl Clock for NormalClock {
    fn now(&self) -> Result<Timestamp, unifs_support::Error> {
        validate_timestamp(1_700_000_000_000)
    }
}

enum ScriptStep {
    AcceptConnection,
    AcceptDeadline,
}

/// State the test keeps a handle to, shared with the fake port (§12).
#[derive(Default)]
struct Shared {
    bound: bool,
    listener_open: bool,
    steps: VecDeque<ScriptStep>,
}

struct SharedPort {
    shared: Rc<RefCell<Shared>>,
}

impl SharedPort {
    fn new(shared: Rc<RefCell<Shared>>) -> Self {
        Self { shared }
    }

    fn pop(&self) -> ScriptStep {
        self.shared.borrow_mut().steps.pop_front().unwrap_or_else(|| panic!("script exhausted"))
    }
}

impl LoopbackPort for SharedPort {
    fn bind_loopback(&mut self) -> Result<NonZeroU16, unifs_oauth_kit::Error> {
        let mut shared = self.shared.borrow_mut();
        shared.bound = true;
        shared.listener_open = true;
        Ok(NonZeroU16::new(49_152).unwrap())
    }

    fn accept_until(&mut self, _d: Timestamp, cancel: &mut dyn FnMut() -> bool) -> Accepted {
        if cancel() {
            return Accepted::Cancelled;
        }
        match self.pop() {
            ScriptStep::AcceptConnection => Accepted::Connection,
            ScriptStep::AcceptDeadline => Accepted::Deadline,
        }
    }

    fn read_request(&mut self, _d: Timestamp, cancel: &mut dyn FnMut() -> bool) -> ReadOutcome {
        if cancel() {
            return ReadOutcome::Dropped;
        }
        panic!("script mismatch: read")
    }

    fn write_response(&mut self, _bytes: &[u8]) -> ResponseWritten {
        ResponseWritten::Sent
    }

    fn close_connection(&mut self) {}

    fn close_listener(&mut self) {
        self.shared.borrow_mut().listener_open = false;
    }
}

/// One cancellation check shared by begin, the driver and the port.
struct CancelCheck {
    state: Rc<RefCell<bool>>,
}

impl CancelCheck {
    fn new() -> Self {
        Self { state: Rc::new(RefCell::new(false)) }
    }

    fn set(&self) {
        *self.state.borrow_mut() = true;
    }

    fn closure(&self) -> impl FnMut() -> bool + '_ {
        let state = self.state.clone();
        move || *state.borrow()
    }
}

/// The clock advanced past the deadline with no connection gives timeout
/// (§6.4; §11 item 13).
#[test]
fn deadline_without_connection_gives_timeout() {
    let shared = Rc::new(RefCell::new(Shared {
        steps: VecDeque::from([ScriptStep::AcceptDeadline]),
        ..Shared::default()
    }));
    let cancel = CancelCheck::new();
    let mut check = cancel.closure();
    let session =
        begin_loopback(REDIRECT_PATH, &mut check, Box::new(SharedPort::new(shared))).unwrap();
    let err = await_callback(
        session,
        &expected_state(),
        CONSENT_TIMEOUT_DEFAULT_MS,
        &mut check,
        &NormalClock,
    )
    .unwrap_err();
    assert_eq!(err.code(), "oauth.wait.timeout");
}

/// Cancellation already set at begin binds nothing and returns cancelled
/// (§6.4; §11 item 13).
#[test]
fn cancelled_before_begin_binds_nothing() {
    let shared = Rc::new(RefCell::new(Shared {
        steps: VecDeque::from([ScriptStep::AcceptDeadline]),
        ..Shared::default()
    }));
    let cancel = CancelCheck::new();
    cancel.set();
    let mut check = cancel.closure();
    let session =
        begin_loopback(REDIRECT_PATH, &mut check, Box::new(SharedPort::new(shared.clone())));
    let err = match session {
        Ok(_session) => panic!("begin accepted a set cancellation check"),
        Err(err) => err,
    };
    assert_eq!(err.code(), "oauth.wait.cancelled");
    assert!(!shared.borrow().bound, "begin bound a listener despite cancellation");
}

/// Cancellation set during the wait gives cancelled and closes the listener
/// (§6.4; §11 item 13).
#[test]
fn cancelled_during_wait_closes_listener() {
    let shared = Rc::new(RefCell::new(Shared {
        steps: VecDeque::from([ScriptStep::AcceptConnection]),
        ..Shared::default()
    }));
    let cancel = CancelCheck::new();
    let mut check = cancel.closure();
    let session =
        begin_loopback(REDIRECT_PATH, &mut check, Box::new(SharedPort::new(shared.clone())))
            .unwrap();
    // The user aborts while the kit is waiting.
    cancel.set();
    let err = await_callback(
        session,
        &expected_state(),
        CONSENT_TIMEOUT_DEFAULT_MS,
        &mut check,
        &NormalClock,
    )
    .unwrap_err();
    assert_eq!(err.code(), "oauth.wait.cancelled");
    assert!(!shared.borrow().listener_open, "listener stayed open after cancellation");
}

/// A deadline outside the timestamp bounds gives the wrapped clock error
/// (§6.4; §11 item 13).
#[test]
fn deadline_outside_bounds_gives_wrapped_clock_error() {
    let shared = Rc::new(RefCell::new(Shared::default()));
    let cancel = CancelCheck::new();
    let mut check = cancel.closure();
    let session =
        begin_loopback(REDIRECT_PATH, &mut check, Box::new(SharedPort::new(shared))).unwrap();
    let err = await_callback(
        session,
        &expected_state(),
        CONSENT_TIMEOUT_DEFAULT_MS,
        &mut check,
        &MaxClock,
    )
    .unwrap_err();
    assert_eq!(err.code(), "support.clock.invalid_timestamp");
}

/// The consent timeout reads from the caller's value with the defaults and
/// bounds of §8.
#[test]
fn consent_timeout_bounds() {
    assert_eq!(CONSENT_TIMEOUT_DEFAULT_MS, 300_000);
    assert_eq!(CONSENT_TIMEOUT_MIN_MS, 1_000);
    assert_eq!(CONSENT_TIMEOUT_MAX_MS, 3_600_000);

    let shared = Rc::new(RefCell::new(Shared {
        steps: VecDeque::from([ScriptStep::AcceptDeadline]),
        ..Shared::default()
    }));
    let cancel = CancelCheck::new();
    let mut check = cancel.closure();
    // 999 is out of range.
    let session = begin_loopback(REDIRECT_PATH, &mut check, Box::new(SharedPort::new(shared)));
    // The session is only dropped if begin failed; on success the wait runs.
    let err = match session {
        Ok(session) => {
            await_callback(session, &expected_state(), 999, &mut check, &NormalClock).unwrap_err()
        }
        Err(err) => err,
    };
    assert_eq!(err.code(), "support.config.out_of_range");
    assert_eq!(err.detail(), "out_of_range");
}

/// The upper consent-timeout bound is accepted (§8).
#[test]
fn consent_timeout_upper_bound_accepted() {
    let shared = Rc::new(RefCell::new(Shared {
        steps: VecDeque::from([ScriptStep::AcceptDeadline]),
        ..Shared::default()
    }));
    let cancel = CancelCheck::new();
    let mut check = cancel.closure();
    let session =
        begin_loopback(REDIRECT_PATH, &mut check, Box::new(SharedPort::new(shared))).unwrap();
    // Validation passes; the wait itself ends with the scripted timeout.
    let err = await_callback(
        session,
        &expected_state(),
        CONSENT_TIMEOUT_MAX_MS,
        &mut check,
        &NormalClock,
    )
    .unwrap_err();
    assert_eq!(err.code(), "oauth.wait.timeout");
}

/// The cancel-poll interval reads from the caller's value with the defaults
/// and bounds of §8; the tokio adapter uses it (§8, §4.6).
#[test]
fn cancel_poll_interval_bounds() {
    assert_eq!(CANCEL_POLL_INTERVAL_DEFAULT_MS, 250);
    assert_eq!(CANCEL_POLL_INTERVAL_MIN_MS, 10);
    assert_eq!(CANCEL_POLL_INTERVAL_MAX_MS, 5_000);
    assert_eq!(validate_cancel_poll_interval(250).unwrap(), 250);
    assert_eq!(validate_cancel_poll_interval(10).unwrap(), 10);
    assert_eq!(validate_cancel_poll_interval(5_000).unwrap(), 5_000);
    assert!(validate_cancel_poll_interval(9).is_err());
    assert!(validate_cancel_poll_interval(5_001).is_err());
}

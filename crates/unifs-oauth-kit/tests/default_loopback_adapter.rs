//! Integration tests for specs/unifs-oauth-kit.md §11 micro-feature 15
//! (default_loopback_adapter, §4.6, §6.4, §5.4): the tokio adapter against
//! a raw TCP client on localhost, with generous deadlines.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{Read, Write};
use std::net::Shutdown;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use unifs_oauth_kit::{
    await_callback, begin_loopback, default_loopback_port, Accepted, LoopbackPort, SecretValue,
};
use unifs_support::{validate_timestamp, Clock, Error as SupportError};
use unifs_types::Timestamp;

const REDIRECT_PATH: &str = "/oauth/callback";
const STATE: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CONSENT_MS: u64 = 3_600_000;
const POLL_MS: u64 = 10;

/// The expected state as the secret value the driver takes (§9).
fn expected_state() -> SecretValue {
    SecretValue::from_bytes(STATE.as_bytes().to_vec())
}

/// Real-time injected clock: the tokio adapter anchors deadline timestamps
/// onto the OS timer, so the tests that wait for real events use the same
/// wall clock (§6.4).
struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Result<Timestamp, SupportError> {
        let unix_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| i64::try_from(d.as_millis()).unwrap_or(0))
            .unwrap_or(0);
        validate_timestamp(unix_ms)
    }
}

/// Always fails; the adapter must wrap the injected clock error (§1.2).
struct FailingClock;

impl Clock for FailingClock {
    fn now(&self) -> Result<Timestamp, SupportError> {
        Err(SupportError::invalid_timestamp())
    }
}

fn no_cancel() -> bool {
    false
}

/// The multi-thread runtime this suite shares; the adapter must be built
/// inside a tokio context, so each test enters `block_on` to construct it.
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap()
}

/// Bind gives a non-zero port on 127.0.0.1 (§4.6).
#[test]
fn bind_gives_nonzero_loopback_port() {
    let rt = runtime();
    let port = rt.block_on(async { default_loopback_port(POLL_MS, &SystemClock).unwrap() });
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(port)).unwrap();
    assert!(session.port_number() > 0);
}

/// A deadline at the edge of the timestamp range does not overflow the
/// monotonic anchor; cancellation still ends the wait (§4.6, §6.4).
#[test]
fn extreme_deadline_does_not_panic() {
    let rt = runtime();
    let mut adapter = rt.block_on(async { default_loopback_port(POLL_MS, &SystemClock).unwrap() });
    adapter.bind_loopback().unwrap();
    let mut cancel = || true;
    let accepted = adapter.accept_until(Timestamp { unix_ms: i64::MAX }, &mut cancel);
    assert_eq!(accepted, Accepted::Cancelled);
}

/// A raw client sends a valid callback and receives the success page and
/// the code (§11 item 15).
#[test]
fn raw_client_receives_success_page_and_code() {
    let rt = runtime();
    let adapter = rt.block_on(async { default_loopback_port(POLL_MS, &SystemClock).unwrap() });
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(adapter)).unwrap();
    let port_number = session.port_number();

    let client = std::thread::spawn(move || {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port_number)).unwrap();
        let request =
            format!("GET /oauth/callback?code=xyz&state={STATE} HTTP/1.1\r\nHost: x\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = Vec::new();
        let _ = stream.read_to_end(&mut response);
        response
    });

    let code = await_callback(session, &expected_state(), CONSENT_MS, &mut no_cancel, &SystemClock)
        .unwrap();
    assert_eq!(code.bytes(), b"xyz");

    let response = client.join().unwrap();
    let text = String::from_utf8(response).unwrap();
    assert!(text.starts_with("HTTP/1.1 200 OK\r\n"), "response: {text:?}");
    assert!(text.contains("You can close this tab"), "response: {text:?}");
}

/// A 9000-byte header block gives 400 and the wait continues (§5.4).
#[test]
fn oversized_header_block_gets_400_and_wait_continues() {
    let rt = runtime();
    let adapter = rt.block_on(async { default_loopback_port(POLL_MS, &SystemClock).unwrap() });
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(adapter)).unwrap();
    let port_number = session.port_number();

    let client = std::thread::spawn(move || {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port_number)).unwrap();
        let junk = vec![b'a'; 9000];
        stream.write_all(b"GET /oauth/callback ").unwrap();
        stream.write_all(&junk).unwrap();
        stream.write_all(b" HTTP/1.1\r\n\r\n").unwrap();
        let mut response = Vec::new();
        let _ = stream.read_to_end(&mut response);
        response
    });

    // Wait for the oversized request to be answered, then send the real
    // callback from a second client.
    std::thread::sleep(Duration::from_millis(300));
    let second = std::thread::spawn(move || {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port_number)).unwrap();
        let request =
            format!("GET /oauth/callback?code=abc&state={STATE} HTTP/1.1\r\nHost: x\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = Vec::new();
        let _ = stream.read_to_end(&mut response);
        response
    });

    let code = await_callback(session, &expected_state(), CONSENT_MS, &mut no_cancel, &SystemClock)
        .unwrap();
    assert_eq!(code.bytes(), b"abc");

    let first = String::from_utf8(client.join().unwrap()).unwrap();
    assert!(first.starts_with("HTTP/1.1 400 Bad Request\r\n"), "first: {first:?}");
    let second = String::from_utf8(second.join().unwrap()).unwrap();
    assert!(second.starts_with("HTTP/1.1 200 OK\r\n"), "second: {second:?}");
}

/// A client that connects and sends nothing is dropped at the deadline
/// (§4.6, §6.4).
#[test]
fn silent_client_is_dropped_at_the_deadline() {
    let rt = runtime();
    let adapter = rt.block_on(async { default_loopback_port(POLL_MS, &SystemClock).unwrap() });
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(adapter)).unwrap();
    let port_number = session.port_number();

    let client = std::thread::spawn(move || {
        let stream = std::net::TcpStream::connect(("127.0.0.1", port_number)).unwrap();
        // Hold the connection open; send nothing. The minimum consent
        // timeout bounds the wait at one second (§8).
        let mut held = stream;
        let _ = held.set_read_timeout(Some(Duration::from_secs(5)));
        let mut sink = Vec::new();
        let _ = held.read_to_end(&mut sink);
    });

    let start = Instant::now();
    let err = await_callback(session, &expected_state(), 1_000, &mut no_cancel, &SystemClock)
        .unwrap_err();
    let elapsed = start.elapsed();
    assert_eq!(err.code(), "oauth.wait.timeout");
    assert!(elapsed < Duration::from_secs(10), "timeout took {elapsed:?}");
    drop(client);
}

/// A connection that reaches EOF with partial bytes is dropped without a
/// response; the wait continues and a later callback still succeeds (§4.6).
#[test]
fn partial_request_at_eof_is_dropped_without_response() {
    let rt = runtime();
    let adapter = rt.block_on(async { default_loopback_port(POLL_MS, &SystemClock).unwrap() });
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(adapter)).unwrap();
    let port_number = session.port_number();

    let client = std::thread::spawn(move || {
        // First connection: a request line without the blank line, then EOF.
        let mut first = std::net::TcpStream::connect(("127.0.0.1", port_number)).unwrap();
        first.write_all(b"GET /oauth/callback?code=partial").unwrap();
        first.shutdown(Shutdown::Write).unwrap();
        let mut first_response = Vec::new();
        let _ = first.read_to_end(&mut first_response);

        // Second connection: the real callback.
        let mut second = std::net::TcpStream::connect(("127.0.0.1", port_number)).unwrap();
        let request =
            format!("GET /oauth/callback?code=abc&state={STATE} HTTP/1.1\r\nHost: x\r\n\r\n");
        second.write_all(request.as_bytes()).unwrap();
        let mut second_response = Vec::new();
        let _ = second.read_to_end(&mut second_response);
        (first_response, second_response)
    });

    let code = await_callback(session, &expected_state(), CONSENT_MS, &mut no_cancel, &SystemClock)
        .unwrap();
    assert_eq!(code.bytes(), b"abc");

    let (first, second) = client.join().unwrap();
    assert!(first.is_empty(), "partial EOF must not be answered: {first:?}");
    assert!(
        second.starts_with(b"HTTP/1.1 200 OK\r\n"),
        "second response: {:?}",
        String::from_utf8_lossy(&second)
    );
}

/// Cancellation is seen within one poll interval (§6.4).
#[test]
fn cancellation_is_seen_within_one_poll_interval() {
    let rt = runtime();
    let adapter = rt.block_on(async { default_loopback_port(POLL_MS, &SystemClock).unwrap() });
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(adapter)).unwrap();
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = cancelled.clone();
    let setter = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        flag.store(true, Ordering::SeqCst);
    });
    let cancel = &mut || cancelled.load(Ordering::SeqCst);
    let start = Instant::now();
    // The consent timeout is an hour; only the poll can end this wait.
    let err =
        await_callback(session, &expected_state(), CONSENT_MS, cancel, &SystemClock).unwrap_err();
    let elapsed = start.elapsed();
    assert_eq!(err.code(), "oauth.wait.cancelled");
    assert!(elapsed < Duration::from_secs(10), "cancellation took {elapsed:?}");
    setter.join().unwrap();
}

/// After success a connection to the old port is refused (§6.3).
#[test]
fn port_refused_after_success() {
    let rt = runtime();
    let adapter = rt.block_on(async { default_loopback_port(POLL_MS, &SystemClock).unwrap() });
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(adapter)).unwrap();
    let port_number = session.port_number();

    let client = std::thread::spawn(move || {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port_number)).unwrap();
        let request =
            format!("GET /oauth/callback?code=xyz&state={STATE} HTTP/1.1\r\nHost: x\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = Vec::new();
        let _ = stream.read_to_end(&mut response);
        response
    });

    let _code =
        await_callback(session, &expected_state(), CONSENT_MS, &mut no_cancel, &SystemClock)
            .unwrap();
    let _ = client.join().unwrap();

    let refused = std::net::TcpStream::connect(("127.0.0.1", port_number));
    assert!(refused.is_err(), "the old port accepted a connection after success");
}

/// The adapter must be constructed inside a tokio context; outside one it
/// reports the runtime error, not a bind failure (§1.2, §7.2).
#[test]
fn construction_outside_a_runtime_returns_an_error() {
    match default_loopback_port(POLL_MS, &SystemClock) {
        Err(err) => assert_eq!(err.code(), "oauth.listener.runtime_unavailable"),
        Ok(_) => panic!("must not construct outside a tokio runtime"),
    }
}

/// A `current_thread` runtime cannot drive IO while its only thread is
/// blocked, so construction is rejected instead of hanging later (§4.6).
#[test]
fn current_thread_runtime_is_rejected_at_construction() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let result = rt.block_on(async { default_loopback_port(POLL_MS, &SystemClock) });
    match result {
        Err(err) => assert_eq!(err.code(), "oauth.listener.runtime_unavailable"),
        Ok(_) => panic!("a current_thread runtime must be rejected"),
    }
}

/// The anchor comes from the injected clock; a clock error is wrapped and
/// construction fails (§1.2, §7.1).
#[test]
fn anchor_clock_error_is_wrapped() {
    let rt = runtime();
    let result = rt.block_on(async { default_loopback_port(POLL_MS, &FailingClock) });
    match result {
        Err(err) => assert_eq!(err.code(), "support.clock.invalid_timestamp"),
        Ok(_) => panic!("a failing injected clock must fail construction"),
    }
}

/// The adapter is safe to drive from async code on a multi-thread runtime:
/// `block_in_place` keeps the other workers available (§1.2, §4.6).
#[test]
fn async_caller_on_multi_thread_runtime_succeeds() {
    let rt = runtime();
    let adapter = rt.block_on(async { default_loopback_port(POLL_MS, &SystemClock).unwrap() });
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(adapter)).unwrap();
    let port_number = session.port_number();

    let client = std::thread::spawn(move || {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port_number)).unwrap();
        let request =
            format!("GET /oauth/callback?code=xyz&state={STATE} HTTP/1.1\r\nHost: x\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = Vec::new();
        let _ = stream.read_to_end(&mut response);
        response
    });

    let code = rt.block_on(async move {
        await_callback(session, &expected_state(), CONSENT_MS, &mut no_cancel, &SystemClock)
            .unwrap()
    });
    assert_eq!(code.bytes(), b"xyz");
    let response = client.join().unwrap();
    assert!(
        response.starts_with(b"HTTP/1.1 200 OK\r\n"),
        "response: {:?}",
        String::from_utf8_lossy(&response)
    );
}

/// Driving a bound session from a `current_thread` runtime must report a
/// failure outcome instead of hanging or panicking: blocking would stop the
/// only driver, so the adapter declines (§1.2, §4.6).
#[test]
fn current_thread_operation_returns_failure_instead_of_panicking() {
    let rt = runtime();
    let adapter = rt.block_on(async { default_loopback_port(POLL_MS, &SystemClock).unwrap() });
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(adapter)).unwrap();
    let current_thread =
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let result = current_thread.block_on(async move {
        await_callback(session, &expected_state(), CONSENT_MS, &mut no_cancel, &SystemClock)
    });
    match result {
        Err(err) => assert_eq!(err.code(), "oauth.listener.io_failed"),
        Ok(_) => panic!("a current_thread operation must not hang or panic"),
    }
}

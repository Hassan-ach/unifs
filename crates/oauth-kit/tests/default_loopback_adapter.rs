#![allow(clippy::unwrap_used, clippy::panic)]

use std::io::{Read, Write};
use std::net::Shutdown;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use oauth_kit::{
    await_callback, begin_loopback, default_loopback_port, Accepted, LoopbackPort, SecretValue,
};
use support::{validate_timestamp, Clock, Error as SupportError};
use types::Timestamp;

const REDIRECT_PATH: &str = "/oauth/callback";
const STATE: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CONSENT_MS: u64 = 3_600_000;
const POLL_MS: u64 = 10;

fn expected_state() -> SecretValue {
    SecretValue::from_bytes(STATE.as_bytes().to_vec())
}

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

struct FailingClock;

impl Clock for FailingClock {
    fn now(&self) -> Result<Timestamp, SupportError> {
        Err(SupportError::invalid_timestamp())
    }
}

fn no_cancel() -> bool {
    false
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap()
}

#[test]
fn bind_gives_nonzero_loopback_port() {
    let rt = runtime();
    let port = rt.block_on(async { default_loopback_port(POLL_MS, &SystemClock).unwrap() });
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(port)).unwrap();
    assert!(session.port_number() > 0);
}

#[test]
fn extreme_deadline_does_not_panic() {
    let rt = runtime();
    let mut adapter = rt.block_on(async { default_loopback_port(POLL_MS, &SystemClock).unwrap() });
    adapter.bind_loopback().unwrap();
    let mut cancel = || true;
    let accepted = adapter.accept_until(Timestamp { unix_ms: i64::MAX }, &mut cancel);
    assert_eq!(accepted, Accepted::Cancelled);
}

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

#[test]
fn silent_client_is_dropped_at_the_deadline() {
    let rt = runtime();
    let adapter = rt.block_on(async { default_loopback_port(POLL_MS, &SystemClock).unwrap() });
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(adapter)).unwrap();
    let port_number = session.port_number();

    let client = std::thread::spawn(move || {
        let stream = std::net::TcpStream::connect(("127.0.0.1", port_number)).unwrap();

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

#[test]
fn idle_connection_does_not_starve_the_real_callback() {
    let rt = runtime();
    let adapter = rt.block_on(async { default_loopback_port(POLL_MS, &SystemClock).unwrap() });
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(adapter)).unwrap();
    let port_number = session.port_number();

    let client = std::thread::spawn(move || {
        let mut idle = std::net::TcpStream::connect(("127.0.0.1", port_number)).unwrap();
        let mut sink = Vec::new();
        let _ = idle.read_to_end(&mut sink);
        std::thread::sleep(Duration::from_millis(200));

        let Ok(mut stream) = std::net::TcpStream::connect(("127.0.0.1", port_number)) else {
            return Vec::new();
        };
        let request =
            format!("GET /oauth/callback?code=abc&state={STATE} HTTP/1.1\r\nHost: x\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = Vec::new();
        let _ = stream.read_to_end(&mut response);
        response
    });

    let code =
        await_callback(session, &expected_state(), 5_000, &mut no_cancel, &SystemClock).unwrap();
    assert_eq!(code.bytes(), b"abc");

    let response = client.join().unwrap();
    let text = String::from_utf8(response).unwrap();
    assert!(text.starts_with("HTTP/1.1 200 OK\r\n"), "response: {text:?}");
    assert!(text.contains("You can close this tab"), "response: {text:?}");
}

#[test]
fn partial_request_at_eof_is_dropped_without_response() {
    let rt = runtime();
    let adapter = rt.block_on(async { default_loopback_port(POLL_MS, &SystemClock).unwrap() });
    let session = begin_loopback(REDIRECT_PATH, &mut no_cancel, Box::new(adapter)).unwrap();
    let port_number = session.port_number();

    let client = std::thread::spawn(move || {
        let mut first = std::net::TcpStream::connect(("127.0.0.1", port_number)).unwrap();
        first.write_all(b"GET /oauth/callback?code=partial").unwrap();
        first.shutdown(Shutdown::Write).unwrap();
        let mut first_response = Vec::new();
        let _ = first.read_to_end(&mut first_response);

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

    let err =
        await_callback(session, &expected_state(), CONSENT_MS, cancel, &SystemClock).unwrap_err();
    let elapsed = start.elapsed();
    assert_eq!(err.code(), "oauth.wait.cancelled");
    assert!(elapsed < Duration::from_secs(10), "cancellation took {elapsed:?}");
    setter.join().unwrap();
}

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

#[test]
fn construction_outside_a_runtime_returns_an_error() {
    match default_loopback_port(POLL_MS, &SystemClock) {
        Err(err) => assert_eq!(err.code(), "oauth.listener.runtime_unavailable"),
        Ok(_) => panic!("must not construct outside a tokio runtime"),
    }
}

#[test]
fn current_thread_runtime_is_rejected_at_construction() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let result = rt.block_on(async { default_loopback_port(POLL_MS, &SystemClock) });
    match result {
        Err(err) => assert_eq!(err.code(), "oauth.listener.runtime_unavailable"),
        Ok(_) => panic!("a current_thread runtime must be rejected"),
    }
}

#[test]
fn anchor_clock_error_is_wrapped() {
    let rt = runtime();
    let result = rt.block_on(async { default_loopback_port(POLL_MS, &FailingClock) });
    match result {
        Err(err) => assert_eq!(err.code(), "support.clock.invalid_timestamp"),
        Ok(_) => panic!("a failing injected clock must fail construction"),
    }
}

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

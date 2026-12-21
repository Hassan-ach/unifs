#![allow(clippy::expect_used, clippy::panic)]

mod common;

use std::io::Write;
use std::sync::{Arc, Mutex};

use common::{block_on, TestRng};
use storage::{plan_retry, Error, NoRetryControl, RetryPolicy};
use support::AppConfig;

#[derive(Clone)]
struct SharedBuffer(Arc<Mutex<Vec<u8>>>);

impl Write for SharedBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().map_err(|_| std::io::Error::other("poisoned"))?.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn policy() -> RetryPolicy {
    RetryPolicy::from(&AppConfig::defaults())
}

fn provider(error: provider_api::Error) -> Error {
    Error::Provider(error)
}

fn capture<T>(run: impl FnOnce() -> T) -> (T, String) {
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer({
            let buffer = Arc::clone(&buffer);
            move || SharedBuffer(Arc::clone(&buffer))
        })
        .finish();
    let output = tracing::subscriber::with_default(subscriber, run);
    let bytes = buffer.lock().expect("log buffer").clone();
    (output, String::from_utf8(bytes).expect("logs are UTF-8"))
}

fn plan(error: &Error, attempt: u32, seed: u64) -> (bool, String) {
    let policy = policy();
    let mut rng = TestRng::new(seed);
    let (result, logs) =
        capture(|| block_on(plan_retry(error, attempt, &policy, &mut rng, &NoRetryControl)));
    (result.expect("plan"), logs)
}

#[test]
fn a_transient_error_below_the_maximum_logs_a_retry() {
    let (planned, logs) = plan(&provider(provider_api::Error::transient()), 0, 11);
    assert!(planned);
    assert!(logs.contains("retry.decision"), "{logs}");
    assert!(logs.contains("decision=retry"), "{logs}");
    assert!(logs.contains("error_code=provider.transient"), "{logs}");
    assert!(logs.contains("error_kind=Transient"), "{logs}");
    assert!(logs.contains("max_retries="), "{logs}");
}

#[test]
fn a_rate_limited_error_logs_the_advertised_wait() {
    let (planned, logs) = plan(&provider(provider_api::Error::rate_limited(Some(9_000))), 0, 12);
    assert!(planned);
    assert!(logs.contains("decision=wait"), "{logs}");
    assert!(logs.contains("delay_ms=9000"), "{logs}");
    assert!(logs.contains("retry_after_ms=9000"), "{logs}");
}

#[test]
fn an_exhausted_transient_error_logs_a_failure() {
    let policy = policy();
    let (planned, logs) =
        plan(&provider(provider_api::Error::transient()), policy.max_retries(), 13);
    assert!(!planned);
    assert!(logs.contains("decision=fail"), "{logs}");
    assert!(logs.contains("delay_ms=0"), "{logs}");
}

#[test]
fn an_auth_expired_error_logs_a_user_action() {
    let (planned, logs) = plan(&provider(provider_api::Error::auth_expired()), 0, 14);
    assert!(!planned);
    assert!(logs.contains("decision=user_action"), "{logs}");
    assert!(logs.contains("delay_ms=0"), "{logs}");
}

#[test]
fn retry_logs_never_contain_credentials() {
    let (_, logs) = plan(&provider(provider_api::Error::auth_expired()), 0, 15);
    for secret in ["access_token", "refresh_token", "client_secret", "Bearer", "ya29."] {
        assert!(!logs.contains(secret), "{secret} leaked: {logs}");
    }
}

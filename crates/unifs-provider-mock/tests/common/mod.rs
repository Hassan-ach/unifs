#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

//! Deterministic test doubles shared by the mock provider's tests.

use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use unifs_provider_api::{AuthHost, CancelFlag, Clock, QuotaState};
use unifs_provider_mock::{build_factory, MockFactory};
use unifs_types::Timestamp;

pub const DEFAULT_ALIGNMENT: u64 = 262_144;
pub const DEFAULT_TOTAL: u64 = 16_106_127_360;

/// A well-formed 9-byte credential this run never authorized (spec §5.2).
pub fn fabricated_credentials(account: u64) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(9);
    bytes.push(1);
    bytes.extend_from_slice(&account.to_be_bytes());
    bytes
}

pub fn clock(millis: i64) -> Arc<dyn Clock> {
    Arc::new(TestClock::new(millis))
}

/// A clock whose `now` always fails (spec §5.3).
pub fn failing_clock() -> Arc<dyn Clock> {
    let clock = TestClock::new(0);
    clock.fail();
    clock.shared()
}

/// Clock with an adjustable millisecond count and an optional read failure.
pub struct TestClock {
    millis: Arc<AtomicI64>,
    fail: AtomicBool,
}

impl TestClock {
    pub fn new(millis: i64) -> Self {
        Self { millis: Arc::new(AtomicI64::new(millis)), fail: AtomicBool::new(false) }
    }

    pub fn shared(&self) -> Arc<dyn Clock> {
        Arc::new(Self {
            millis: Arc::clone(&self.millis),
            fail: AtomicBool::new(self.fail.load(Ordering::SeqCst)),
        })
    }

    pub fn set_millis(&self, millis: i64) {
        self.millis.store(millis, Ordering::SeqCst);
    }

    pub fn fail(&self) {
        self.fail.store(true, Ordering::SeqCst);
    }
}

impl Clock for TestClock {
    fn now(&self) -> Result<Timestamp, unifs_support::Error> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(unifs_support::Error::invalid_timestamp());
        }
        Ok(Timestamp { unix_ms: self.millis.load(Ordering::SeqCst) })
    }
}

/// Lent authorization host. The mock must never call `open_url`.
pub struct TestHost {
    clock: Arc<dyn Clock>,
    cancel: CancelFlag,
    opens: AtomicUsize,
}

impl TestHost {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self { clock, cancel: CancelFlag::new(), opens: AtomicUsize::new(0) }
    }

    pub fn cancel(&self) -> &CancelFlag {
        &self.cancel
    }

    pub fn open_count(&self) -> usize {
        self.opens.load(Ordering::SeqCst)
    }
}

impl AuthHost for TestHost {
    fn open_url(&self, _url: &[u8]) -> Result<(), unifs_provider_api::Error> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn cancel_flag(&self) -> &CancelFlag {
        &self.cancel
    }

    fn clock(&self) -> &dyn Clock {
        self.clock.as_ref()
    }
}

pub fn default_factory(clock: Arc<dyn Clock>) -> MockFactory {
    factory_with(
        clock,
        DEFAULT_ALIGNMENT,
        true,
        QuotaState::Finite { total_bytes: DEFAULT_TOTAL, used_bytes: 0 },
    )
}

pub fn factory_with(
    clock: Arc<dyn Clock>,
    alignment: u64,
    range_reads: bool,
    quota: QuotaState,
) -> MockFactory {
    build_factory(clock, alignment, range_reads, quota).expect("valid factory configuration")
}

/// Provider futures are immediately ready; no runtime is needed to drive them.
pub fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::noop();
    let mut context = Context::from_waker(waker);
    let mut future = Box::pin(future);
    match future.as_mut().poll(&mut context) {
        Poll::Ready(output) => output,
        Poll::Pending => panic!("provider future was not immediately ready"),
    }
}

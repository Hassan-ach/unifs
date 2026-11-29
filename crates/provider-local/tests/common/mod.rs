#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use provider_api::{AuthHost, CancelFlag, Clock, QuotaState};
use provider_local::{build_factory, MockFactory};
use types::Timestamp;

pub const DEFAULT_ALIGNMENT: u64 = 262_144;
pub const DEFAULT_TOTAL: u64 = 16_106_127_360;

pub struct DevRng(u8);

impl DevRng {
    pub fn new() -> Self {
        Self(17)
    }
}

impl support::Rng for DevRng {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), support::Error> {
        for byte in dest {
            *byte = self.0;
            self.0 = self.0.wrapping_add(1);
        }
        Ok(())
    }
}

pub fn dev_rng() -> Box<dyn support::Rng + Send> {
    Box::new(DevRng::new())
}

pub fn fabricated_credentials(account: u64) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(9);
    bytes.push(1);
    bytes.extend_from_slice(&account.to_be_bytes());
    bytes
}

pub fn clock(millis: i64) -> Arc<dyn Clock> {
    Arc::new(TestClock::new(millis))
}

pub fn failing_clock() -> Arc<dyn Clock> {
    let clock = TestClock::new(0);
    clock.fail();
    clock.shared()
}

pub struct TestClock {
    millis: Arc<AtomicI64>,
    fail: Arc<AtomicBool>,
}

impl TestClock {
    pub fn new(millis: i64) -> Self {
        Self { millis: Arc::new(AtomicI64::new(millis)), fail: Arc::new(AtomicBool::new(false)) }
    }

    pub fn shared(&self) -> Arc<dyn Clock> {
        Arc::new(Self { millis: Arc::clone(&self.millis), fail: Arc::clone(&self.fail) })
    }

    pub fn set_millis(&self, millis: i64) {
        self.millis.store(millis, Ordering::SeqCst);
    }

    pub fn fail(&self) {
        self.fail.store(true, Ordering::SeqCst);
    }
}

impl Clock for TestClock {
    fn now(&self) -> Result<Timestamp, support::Error> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(support::Error::invalid_timestamp());
        }
        Ok(Timestamp { unix_ms: self.millis.load(Ordering::SeqCst) })
    }
}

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
    fn open_url(&self, _url: &[u8]) -> Result<(), provider_api::Error> {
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

pub fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::noop();
    let mut context = Context::from_waker(waker);
    let mut future = Box::pin(future);
    match future.as_mut().poll(&mut context) {
        Poll::Ready(output) => output,
        Poll::Pending => panic!("provider future was not immediately ready"),
    }
}

impl TestClock {
    pub fn millis(&self) -> i64 {
        self.millis.load(Ordering::SeqCst)
    }
}

static ROOT_COUNTER: AtomicUsize = AtomicUsize::new(0);

pub fn temp_root(label: &str) -> std::path::PathBuf {
    let id = ROOT_COUNTER.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir()
        .join(format!("unifs-provider-local-{}-{label}-{id}", std::process::id()));
    std::fs::create_dir_all(&path).expect("test root");
    path
}

struct SleepState {
    last_request: Option<u64>,
    released: bool,
    requests: Vec<u64>,
}

pub struct StepSleeper {
    state: std::sync::Arc<std::sync::Mutex<SleepState>>,
}

impl StepSleeper {
    pub fn new() -> Self {
        Self {
            state: std::sync::Arc::new(std::sync::Mutex::new(SleepState {
                last_request: None,
                released: false,
                requests: Vec::new(),
            })),
        }
    }

    pub fn release(&self) {
        self.state.lock().expect("sleeper").released = true;
    }

    pub fn requested(&self) -> Vec<u64> {
        self.state.lock().expect("sleeper").requests.clone()
    }

    fn last_request(&self) -> u64 {
        self.state.lock().expect("sleeper").last_request.unwrap_or_default()
    }
}

struct SleepFuture {
    millis: u64,
    state: std::sync::Arc<std::sync::Mutex<SleepState>>,
}

impl Future for SleepFuture {
    type Output = Result<(), provider_api::Error>;

    fn poll(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut state = self.state.lock().expect("sleeper");
        if state.released {
            state.released = false;
            return Poll::Ready(Ok(()));
        }
        Poll::Pending
    }
}

impl provider_local::Sleeper for StepSleeper {
    fn sleep(&self, millis: u64) -> provider_api::ProviderFuture<'static, ()> {
        {
            let mut state = self.state.lock().expect("sleeper");
            state.last_request = Some(millis);
            state.requests.push(millis);
        }
        Box::pin(SleepFuture { millis, state: std::sync::Arc::clone(&self.state) })
    }
}

pub struct ImmediateSleeper;

impl provider_local::Sleeper for ImmediateSleeper {
    fn sleep(&self, _millis: u64) -> provider_api::ProviderFuture<'static, ()> {
        Box::pin(std::future::ready(Ok(())))
    }
}

pub fn drive_delayed<F: Future>(future: F, sleeper: &StepSleeper, clock: &TestClock) -> F::Output {
    let waker = Waker::noop();
    let mut context = Context::from_waker(waker);
    let mut future = Box::pin(future);
    for _ in 0..100_000 {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(output) => return output,
            Poll::Pending => {
                let requested = sleeper.last_request().max(1);
                let advance = i64::try_from(requested).expect("sleep chunk fits an i64");
                clock.set_millis(clock.millis() + advance);
                sleeper.release();
            }
        }
    }
    panic!("delayed future never resolved");
}

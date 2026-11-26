#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

//! Deterministic CI harness for the contract suite (specs/unifs-testkit.md §11).
//! The mock factory's clock and the auth host's clock are one manual clock, the
//! host records `open_url` and fails the test if it is called, and the suite
//! input uses prefix `t` and page cap 1000.

use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use unifs_provider_api::{
    AuthHost, CancelFlag, Clock, ConnectedAccount, ProviderFactory, QuotaState,
};
use unifs_provider_mock::{build_factory, MockFactory};
use unifs_testkit::{build_manual_clock, poll_once, ContractInput, ContractReport, Error};

pub const DEFAULT_ALIGNMENT: u64 = 262_144;
pub const DEFAULT_TOTAL: u64 = 16_106_127_360;
pub const PREFIX: &[u8] = b"t";
pub const PAGE_CAP: u64 = 1_000;

/// One manual clock shared by the factory and the host (spec §11).
pub fn manual_clock() -> Arc<dyn Clock> {
    let clock = build_manual_clock(0).expect("zero is an accepted instant");
    Arc::new(clock)
}

/// The CI auth host: it records `open_url` and never expects the call (spec §11).
pub struct TestHost {
    clock: Arc<dyn Clock>,
    cancel: CancelFlag,
    open_url_calls: AtomicUsize,
}

impl TestHost {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self { clock, cancel: CancelFlag::new(), open_url_calls: AtomicUsize::new(0) }
    }

    pub fn open_url_calls(&self) -> usize {
        self.open_url_calls.load(Ordering::SeqCst)
    }
}

impl AuthHost for TestHost {
    fn open_url(&self, _url: &[u8]) -> Result<(), unifs_provider_api::Error> {
        self.open_url_calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn cancel_flag(&self) -> &CancelFlag {
        &self.cancel
    }

    fn clock(&self) -> &dyn Clock {
        self.clock.as_ref()
    }
}

/// Drives an immediately ready provider future (spec §4.3: the mock's are).
pub fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::noop();
    let mut context = Context::from_waker(waker);
    let mut future = Box::pin(future);
    match future.as_mut().poll(&mut context) {
        Poll::Ready(output) => output,
        Poll::Pending => panic!("provider future was not immediately ready"),
    }
}

/// The standard CI factory: alignment 262144, range reads on (spec §11, §8).
pub fn factory(quota: QuotaState) -> Arc<MockFactory> {
    Arc::new(
        build_factory(manual_clock(), DEFAULT_ALIGNMENT, true, quota)
            .expect("valid factory configuration"),
    )
}

/// The standard finite quota the mock tests use.
pub fn standard_quota() -> QuotaState {
    QuotaState::Finite { total_bytes: DEFAULT_TOTAL, used_bytes: 0 }
}

/// Builds a factory, authorizes one account through the shared clock, and
/// returns all three so a test can assert on host calls and build inputs.
pub fn connect(quota: QuotaState) -> (Arc<MockFactory>, TestHost, ConnectedAccount) {
    connect_config(DEFAULT_ALIGNMENT, true, quota)
}

/// The range-disabled connection of section 6.2.3's second branch.
pub fn connect_off(quota: QuotaState) -> (Arc<MockFactory>, TestHost, ConnectedAccount) {
    connect_config(DEFAULT_ALIGNMENT, false, quota)
}

/// Builds a factory at an explicit alignment and range-read flag (spec §8, §11).
pub fn connect_config(
    alignment: u64,
    range_reads: bool,
    quota: QuotaState,
) -> (Arc<MockFactory>, TestHost, ConnectedAccount) {
    let clock = manual_clock();
    let factory = Arc::new(
        build_factory(clock.clone(), alignment, range_reads, quota)
            .expect("valid factory configuration"),
    );
    let host = TestHost::new(clock);
    let account = block_on(factory.authorize(&host)).expect("mock authorization succeeds");
    (factory, host, account)
}

/// The standard suite input: prefix `t`, page cap 1000, the account's own
/// credentials (spec §5.3, §11).
pub fn contract_input(factory: &Arc<MockFactory>, account: ConnectedAccount) -> ContractInput {
    let factory: Arc<dyn ProviderFactory> = factory.clone();
    ContractInput {
        factory,
        provider: account.provider,
        credentials: account.credentials.bytes().to_vec(),
        prefix: PREFIX.to_vec(),
        page_cap: PAGE_CAP,
    }
}

/// Runs the suite to its report; a mock future is never pending.
pub fn run_contract(input: ContractInput) -> ContractReport {
    match try_run_contract(input) {
        Ok(report) => report,
        Err(error) => panic!("the suite returned an error for valid input: {error:?}"),
    }
}

/// Runs the suite keeping the input error for validation tests (spec §6.2).
pub fn try_run_contract(input: ContractInput) -> Result<ContractReport, Error> {
    poll_once(Box::pin(unifs_testkit::run_provider_contract(input)))
        .expect("mock futures are immediately ready")
}

#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use unifs_provider_api::{
    AuthHost, CancelFlag, Clock, ProviderFactory, QuotaState, StorageProvider,
};
use unifs_provider_mock::{build_factory, MockFactory};
use unifs_storage::{
    AccountCapacity, AccountSpace, CommitSink, Error, FlagReason, FlagSink, JournalRecord,
    JournalStore, OperationId, ProgressEvent, ProgressSink, Reservation, ReservationStore,
    RetryControl, StorageChange,
};
use unifs_support::Rng;
use unifs_types::{AccountId, AccountStatus, FileId, ProviderTimestamp, Timestamp};

pub struct TestRng {
    state: u64,
}

impl TestRng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }
}

fn step(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut value = *state;
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

impl Rng for TestRng {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), unifs_support::Error> {
        let mut offset = 0;
        while offset < dest.len() {
            let word = step(&mut self.state).to_be_bytes();
            let take = (dest.len() - offset).min(word.len());
            dest[offset..offset + take].copy_from_slice(&word[..take]);
            offset += take;
        }
        Ok(())
    }
}

pub struct TestClock {
    inner: unifs_testkit::ManualClock,
}

impl TestClock {
    pub fn new(millis: i64) -> Self {
        Self { inner: unifs_testkit::build_manual_clock(millis).expect("manual clock") }
    }
}

impl Clock for TestClock {
    fn now(&self) -> Result<Timestamp, unifs_support::Error> {
        self.inner.now()
    }
}

pub fn timestamp(millis: i64) -> Timestamp {
    Timestamp { unix_ms: millis }
}

pub fn account_id(text: &str) -> AccountId {
    AccountId::parse_str(text).expect("account id")
}

pub fn file_id(text: &str) -> FileId {
    FileId::parse_str(text).expect("file id")
}

pub fn account_space(id: &str, capacity: AccountCapacity, reserved: u64) -> AccountSpace {
    AccountSpace {
        account_id: account_id(id),
        status: AccountStatus::Active,
        priority: 1,
        capacity,
        reserved_bytes: reserved,
        headroom_bytes: 0,
    }
}

pub fn known(id: &str, capacity: u64) -> AccountSpace {
    account_space(id, AccountCapacity::Known(capacity), 0)
}

pub struct MemoryJournal {
    records: Mutex<Vec<JournalRecord>>,
    saves: AtomicUsize,
    fail_after: Option<usize>,
}

impl MemoryJournal {
    pub fn new() -> Self {
        Self { records: Mutex::new(Vec::new()), saves: AtomicUsize::new(0), fail_after: None }
    }

    pub fn failing_after(saves: usize) -> Self {
        Self {
            records: Mutex::new(Vec::new()),
            saves: AtomicUsize::new(0),
            fail_after: Some(saves),
        }
    }

    pub fn records(&self) -> Vec<JournalRecord> {
        self.records.lock().expect("journal lock").clone()
    }

    pub fn save_count(&self) -> usize {
        self.saves.load(Ordering::SeqCst)
    }
}

impl JournalStore for MemoryJournal {
    fn save(&self, record: &JournalRecord) -> Result<(), Error> {
        if let Some(limit) = self.fail_after {
            if self.saves.load(Ordering::SeqCst) >= limit {
                return Err(Error::JournalStore);
            }
        }
        let mut records = self.records.lock().map_err(|_| Error::JournalStore)?;
        records.retain(|existing| existing.operation_id() != record.operation_id());
        records.push(record.clone());
        self.saves.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn load(&self, operation_id: &OperationId) -> Result<Option<JournalRecord>, Error> {
        let records = self.records.lock().map_err(|_| Error::JournalStore)?;
        Ok(records.iter().find(|record| record.operation_id() == operation_id).cloned())
    }

    fn remove(&self, operation_id: &OperationId) -> Result<(), Error> {
        let mut records = self.records.lock().map_err(|_| Error::JournalStore)?;
        records.retain(|record| record.operation_id() != operation_id);
        Ok(())
    }

    fn list(&self) -> Result<Vec<JournalRecord>, Error> {
        Ok(self.records.lock().map_err(|_| Error::JournalStore)?.clone())
    }
}

pub struct MemoryReservations {
    rows: Mutex<Vec<Reservation>>,
}

impl MemoryReservations {
    pub fn new() -> Self {
        Self { rows: Mutex::new(Vec::new()) }
    }

    pub fn rows(&self) -> Vec<Reservation> {
        self.rows.lock().expect("reservation lock").clone()
    }

    pub fn total(&self) -> u64 {
        self.rows().iter().map(|row| row.bytes).sum()
    }
}

impl ReservationStore for MemoryReservations {
    fn set(&self, reservation: &Reservation) -> Result<(), Error> {
        let mut rows = self.rows.lock().map_err(|_| Error::ReservationStore)?;
        if let Some(existing) = rows.iter_mut().find(|row| {
            row.transaction_id == reservation.transaction_id
                && row.account_id == reservation.account_id
        }) {
            existing.bytes = reservation.bytes;
        } else {
            rows.push(reservation.clone());
        }
        Ok(())
    }

    fn release(&self, transaction_id: &OperationId, account_id: &AccountId) -> Result<(), Error> {
        let mut rows = self.rows.lock().map_err(|_| Error::ReservationStore)?;
        rows.retain(|row| {
            !(row.transaction_id == *transaction_id && row.account_id == *account_id)
        });
        Ok(())
    }

    fn release_transaction(&self, transaction_id: &OperationId) -> Result<(), Error> {
        let mut rows = self.rows.lock().map_err(|_| Error::ReservationStore)?;
        rows.retain(|row| row.transaction_id != *transaction_id);
        Ok(())
    }

    fn list(&self) -> Result<Vec<Reservation>, Error> {
        Ok(self.rows.lock().map_err(|_| Error::ReservationStore)?.clone())
    }
}

pub struct RecordingCommit {
    changes: Mutex<Vec<StorageChange>>,
    fail: AtomicBool,
}

impl RecordingCommit {
    pub fn new() -> Self {
        Self { changes: Mutex::new(Vec::new()), fail: AtomicBool::new(false) }
    }

    pub fn failing() -> Self {
        Self { changes: Mutex::new(Vec::new()), fail: AtomicBool::new(true) }
    }

    pub fn changes(&self) -> Vec<StorageChange> {
        self.changes.lock().expect("commit lock").clone()
    }
}

impl CommitSink for RecordingCommit {
    fn commit(&self, change: &StorageChange) -> Result<(), Error> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(Error::CommitFailed);
        }
        self.changes.lock().map_err(|_| Error::CommitFailed)?.push(change.clone());
        Ok(())
    }
}

pub struct RecordingProgress {
    pub events: Mutex<Vec<ProgressEvent>>,
}

impl RecordingProgress {
    pub fn new() -> Self {
        Self { events: Mutex::new(Vec::new()) }
    }

    pub fn phases(&self) -> Vec<unifs_storage::ProgressPhase> {
        self.events.lock().expect("progress lock").iter().map(|event| event.phase).collect()
    }
}

impl ProgressSink for RecordingProgress {
    fn emit(&self, event: &ProgressEvent) {
        if let Ok(mut events) = self.events.lock() {
            events.push(event.clone());
        }
    }
}

pub struct RecordingFlags {
    pub flags: Mutex<Vec<(FileId, FlagReason)>>,
}

impl RecordingFlags {
    pub fn new() -> Self {
        Self { flags: Mutex::new(Vec::new()) }
    }
}

impl FlagSink for RecordingFlags {
    fn flag(&self, file_id: &FileId, reason: FlagReason) {
        if let Ok(mut flags) = self.flags.lock() {
            flags.push((*file_id, reason));
        }
    }
}

pub struct RecordingRetry {
    pub delays: Mutex<Vec<u64>>,
}

impl RecordingRetry {
    pub fn new() -> Self {
        Self { delays: Mutex::new(Vec::new()) }
    }

    pub fn delays(&self) -> Vec<u64> {
        self.delays.lock().expect("retry lock").clone()
    }
}

impl RetryControl for RecordingRetry {
    fn before_retry(&self, delay_ms: u64) -> Result<(), Error> {
        self.delays
            .lock()
            .map_err(|_| Error::Support(unifs_support::Error::entropy_unavailable()))?
            .push(delay_ms);
        Ok(())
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

pub fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::noop();
    let mut context = Context::from_waker(waker);
    let mut future = Box::pin(future);
    match future.as_mut().poll(&mut context) {
        Poll::Ready(output) => output,
        Poll::Pending => panic!("provider future was not immediately ready"),
    }
}

pub fn factory(alignment: u64, quota: QuotaState) -> MockFactory {
    let clock = Arc::new(TestClock::new(1_700_000_000_000));
    build_factory(clock, alignment, true, quota).expect("factory")
}

pub struct Authorized {
    pub provider: Box<dyn StorageProvider>,
    pub credentials: Vec<u8>,
}

pub fn authorize(factory: &MockFactory) -> Authorized {
    let clock: Arc<dyn Clock> = Arc::new(TestClock::new(1_700_000_000_000));
    let host = TestHost::new(clock);
    let account = block_on(factory.authorize(&host)).expect("authorize");
    Authorized { provider: account.provider, credentials: account.credentials.bytes().to_vec() }
}

pub fn provider_time(text: &str) -> ProviderTimestamp {
    ProviderTimestamp::from_provider_string(text.to_owned())
}

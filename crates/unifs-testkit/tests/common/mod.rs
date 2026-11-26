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
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use unifs_provider_api::{
    validate_display_identifier, AccountInfo, AuthHost, ByteRange, CancelFlag, Capabilities, Clock,
    ConnectedAccount, DownloadBody, ListPage, LocationKind, MimeType, ObjectInfo, ObjectName,
    PageRequest, ProviderFactory, ProviderFuture, ProviderId, ProviderObjectId, QuotaState,
    StorageProvider, UploadSession, UploadToken,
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
    contract_input_dyn(factory.clone(), account)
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

/// How a hostile double deviates from the mock it forwards to.
#[derive(Clone)]
pub enum FauxMode {
    /// `account_info` reports this display identifier instead of the mock's
    /// (spec §6.2 case 4's display failure double).
    Display(&'static str),
    /// Every full download returns endless chunks of `x` (the download plan is
    /// specs/unifs-provider-api.md §4.8; the suite's bounded read is the
    /// defense under test).
    EndlessRead,
    /// After a send whose flag was already set is observed, every session the
    /// suite resumes reports one confirmed byte instead of the provider's
    /// offset (specs/unifs-provider-api.md §4.7; spec §6.2.5 case 23's hostile
    /// double). The chain: `begin_upload` wraps the session in
    /// `ObservingSession`, which marks `cancelled_send` when a preset flag is
    /// seen; `resume_upload` then wraps the resumed session in
    /// `BadOffsetSession`, whose `confirmed_offset` always reports 1.
    BadResumeOffset,
}

/// A factory that forwards to the mock and restores hostile providers of one
/// mode. The suite's case 4 restore returns a provider through this factory.
pub struct FauxRestoreFactory {
    inner: Arc<MockFactory>,
    restored_mode: FauxMode,
}

/// Builds the restore-only hostile factory over the mock (spec §6.2 case 4).
pub fn faux_restore_factory(
    inner: Arc<MockFactory>,
    restored_mode: FauxMode,
) -> Arc<dyn ProviderFactory> {
    Arc::new(FauxRestoreFactory { inner, restored_mode })
}

impl ProviderFactory for FauxRestoreFactory {
    fn identify(&self) -> ProviderId {
        self.inner.identify()
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        self.inner.authorize(host)
    }

    fn restore(
        &self,
        credentials: &[u8],
    ) -> Result<Box<dyn StorageProvider>, unifs_provider_api::Error> {
        let provider = self.inner.restore(credentials)?;
        Ok(Box::new(FauxProvider::new(provider, self.restored_mode.clone())))
    }
}

/// A provider that forwards every operation to the mock except the one its mode
/// replaces. Tests use it as the suite input's provider or as a restored one.
pub struct FauxProvider {
    inner: Box<dyn StorageProvider>,
    mode: FauxMode,
    /// Set when a session observed a send whose flag was already set (spec §6.2.5).
    cancelled_send: Arc<AtomicBool>,
}

impl FauxProvider {
    fn new(inner: Box<dyn StorageProvider>, mode: FauxMode) -> Self {
        Self { inner, mode, cancelled_send: Arc::new(AtomicBool::new(false)) }
    }
}

/// A provider error that is already resolved (the mock's futures are).
fn ready<T: Send + 'static>(
    result: Result<T, unifs_provider_api::Error>,
) -> ProviderFuture<'static, T> {
    Box::pin(std::future::ready(result))
}

impl StorageProvider for FauxProvider {
    fn capabilities(&self) -> Result<Capabilities, unifs_provider_api::Error> {
        self.inner.capabilities()
    }

    fn account_info(&self) -> ProviderFuture<'_, AccountInfo> {
        match &self.mode {
            FauxMode::Display(display) => {
                let display = *display;
                Box::pin(async move {
                    let mut info = self.inner.account_info().await?;
                    info.display_identifier = validate_display_identifier(display)?;
                    Ok(info)
                })
            }
            _ => self.inner.account_info(),
        }
    }

    fn ensure_location(&self, kind: LocationKind) -> ProviderFuture<'_, ProviderObjectId> {
        self.inner.ensure_location(kind)
    }

    fn begin_upload<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        name: &'a ObjectName,
        total_size: u64,
        mime: &'a MimeType,
    ) -> ProviderFuture<'a, Box<dyn UploadSession>> {
        match &self.mode {
            FauxMode::BadResumeOffset => Box::pin(async move {
                let session = self.inner.begin_upload(location_id, name, total_size, mime).await?;
                Ok(Box::new(ObservingSession {
                    inner: session,
                    cancelled_send: Arc::clone(&self.cancelled_send),
                }) as Box<dyn UploadSession>)
            }),
            _ => self.inner.begin_upload(location_id, name, total_size, mime),
        }
    }

    fn resume_upload(&self, token: &UploadToken) -> ProviderFuture<'_, Box<dyn UploadSession>> {
        match &self.mode {
            FauxMode::BadResumeOffset if self.cancelled_send.load(Ordering::SeqCst) => {
                let inner = self.inner.resume_upload(token);
                Box::pin(async move {
                    let session = inner.await?;
                    Ok(Box::new(BadOffsetSession { inner: session }) as Box<dyn UploadSession>)
                })
            }
            _ => self.inner.resume_upload(token),
        }
    }

    fn open_download(
        &self,
        object_id: &ProviderObjectId,
        range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn DownloadBody>> {
        match &self.mode {
            FauxMode::EndlessRead => {
                let inner = self.inner.open_download(object_id, range);
                Box::pin(async move {
                    let _body = inner.await?;
                    Ok(Box::new(EndlessBody) as Box<dyn DownloadBody>)
                })
            }
            _ => self.inner.open_download(object_id, range),
        }
    }

    fn stat(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo> {
        self.inner.stat(object_id)
    }

    fn find_by_name(
        &self,
        location_id: &ProviderObjectId,
        name: &ObjectName,
    ) -> ProviderFuture<'_, Vec<ObjectInfo>> {
        self.inner.find_by_name(location_id, name)
    }

    fn list_page<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        request: &'a PageRequest,
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage> {
        self.inner.list_page(location_id, request, cancel)
    }

    fn delete_object(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ()> {
        self.inner.delete_object(object_id)
    }

    fn revoke(&self) -> ProviderFuture<'_, ()> {
        self.inner.revoke()
    }
}

/// A session that records whether any of its sends carried a preset flag
/// (spec §6.2.5). Everything else forwards to the mock.
struct ObservingSession {
    inner: Box<dyn UploadSession>,
    cancelled_send: Arc<AtomicBool>,
}

impl UploadSession for ObservingSession {
    fn token(&self) -> &UploadToken {
        self.inner.token()
    }

    fn confirmed_offset(&self) -> ProviderFuture<'_, u64> {
        self.inner.confirmed_offset()
    }

    fn send_piece<'a>(
        &'a mut self,
        offset: u64,
        piece: &'a [u8],
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, u64> {
        if cancel.is_cancelled() {
            self.cancelled_send.store(true, Ordering::SeqCst);
        }
        self.inner.send_piece(offset, piece, cancel)
    }

    fn finish(self: Box<Self>) -> ProviderFuture<'static, ObjectInfo> {
        self.inner.finish()
    }
}

/// A resumed session that reports one confirmed byte regardless of the
/// provider's state (spec §6.2.5's hostile double for case 23).
struct BadOffsetSession {
    inner: Box<dyn UploadSession>,
}

impl UploadSession for BadOffsetSession {
    fn token(&self) -> &UploadToken {
        self.inner.token()
    }

    fn confirmed_offset(&self) -> ProviderFuture<'_, u64> {
        ready(Ok(1))
    }

    fn send_piece<'a>(
        &'a mut self,
        offset: u64,
        piece: &'a [u8],
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, u64> {
        self.inner.send_piece(offset, piece, cancel)
    }

    fn finish(self: Box<Self>) -> ProviderFuture<'static, ObjectInfo> {
        self.inner.finish()
    }
}

/// A download body whose reads never end (the hostile double for the suite's
/// bounded read of specs/unifs-provider-api.md §4.8 bodies). It holds no inner
/// body: its reads ignore the planned window entirely.
struct EndlessBody;

impl DownloadBody for EndlessBody {
    fn read_chunk<'a>(
        &'a mut self,
        max_len: u64,
        _cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, Vec<u8>> {
        Box::pin(async move { Ok(vec![b'x'; max_len as usize]) })
    }
}

/// The standard suite input over any factory (spec §5.3, §11).
pub fn contract_input_dyn(
    factory: Arc<dyn ProviderFactory>,
    account: ConnectedAccount,
) -> ContractInput {
    ContractInput {
        factory,
        provider: account.provider,
        credentials: account.credentials.bytes().to_vec(),
        prefix: PREFIX.to_vec(),
        page_cap: PAGE_CAP,
    }
}

/// The standard suite input whose provider is a hostile double of one mode.
pub fn with_faux_provider(input: ContractInput, mode: FauxMode) -> ContractInput {
    let inner = input.provider;
    ContractInput { provider: Box::new(FauxProvider::new(inner, mode)), ..input }
}

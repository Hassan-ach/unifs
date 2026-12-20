#![allow(dead_code, clippy::expect_used, clippy::panic)]

use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use provider_api::{
    validate_display_identifier, AccountInfo, AuthHost, ByteRange, CancelFlag, Capabilities, Clock,
    ConnectedAccount, DownloadBody, ListPage, LocationKind, MimeType, ObjectInfo, ObjectName,
    PageRequest, ProviderFactory, ProviderFuture, ProviderId, ProviderObjectId, QuotaState,
    StorageProvider, UploadSession, UploadToken,
};
use provider_local::{build_factory, MockFactory};
use testkit::{build_manual_clock, poll_once, ContractInput, ContractReport, Error};

pub const DEFAULT_ALIGNMENT: u64 = 262_144;
pub const DEFAULT_TOTAL: u64 = 16_106_127_360;
pub const PREFIX: &[u8] = b"t";
pub const PAGE_CAP: u64 = 1_000;

pub fn manual_clock() -> Arc<dyn Clock> {
    let clock = build_manual_clock(0).expect("zero is an accepted instant");
    Arc::new(clock)
}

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
    fn open_url(&self, _url: &[u8]) -> Result<(), provider_api::Error> {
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

pub fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::noop();
    let mut context = Context::from_waker(waker);
    let mut future = Box::pin(future);
    match future.as_mut().poll(&mut context) {
        Poll::Ready(output) => output,
        Poll::Pending => panic!("provider future was not immediately ready"),
    }
}

pub fn factory(quota: QuotaState) -> Arc<MockFactory> {
    Arc::new(
        build_factory(manual_clock(), DEFAULT_ALIGNMENT, true, quota)
            .expect("valid factory configuration"),
    )
}

pub fn standard_quota() -> QuotaState {
    QuotaState::Finite { total_bytes: DEFAULT_TOTAL, used_bytes: 0 }
}

pub fn connect(quota: QuotaState) -> (Arc<MockFactory>, TestHost, ConnectedAccount) {
    connect_config(DEFAULT_ALIGNMENT, true, quota)
}

pub fn connect_off(quota: QuotaState) -> (Arc<MockFactory>, TestHost, ConnectedAccount) {
    connect_config(DEFAULT_ALIGNMENT, false, quota)
}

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

pub fn contract_input(factory: &Arc<MockFactory>, account: ConnectedAccount) -> ContractInput {
    contract_input_dyn(factory.clone(), account)
}

pub fn run_contract(input: ContractInput) -> ContractReport {
    match try_run_contract(input) {
        Ok(report) => report,
        Err(error) => panic!("the suite returned an error for valid input: {error:?}"),
    }
}

pub fn try_run_contract(input: ContractInput) -> Result<ContractReport, Error> {
    poll_once(Box::pin(testkit::run_provider_contract(input)))
        .expect("mock futures are immediately ready")
}

#[derive(Clone)]
pub enum FauxMode {
    Display(&'static str),

    EndlessRead,

    BadResumeOffset,
}

pub struct FauxRestoreFactory {
    inner: Arc<MockFactory>,
    restored_mode: FauxMode,
}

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

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, provider_api::Error> {
        let provider = self.inner.restore(credentials)?;
        Ok(Box::new(FauxProvider::new(provider, self.restored_mode.clone())))
    }
}

pub struct FauxProvider {
    inner: Box<dyn StorageProvider>,
    mode: FauxMode,

    cancelled_send: Arc<AtomicBool>,
}

impl FauxProvider {
    fn new(inner: Box<dyn StorageProvider>, mode: FauxMode) -> Self {
        Self { inner, mode, cancelled_send: Arc::new(AtomicBool::new(false)) }
    }
}

fn ready<T: Send + 'static>(result: Result<T, provider_api::Error>) -> ProviderFuture<'static, T> {
    Box::pin(std::future::ready(result))
}

impl StorageProvider for FauxProvider {
    fn capabilities(&self) -> Result<Capabilities, provider_api::Error> {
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

    fn abort(self: Box<Self>) -> ProviderFuture<'static, ()> {
        self.inner.abort()
    }
}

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

    fn abort(self: Box<Self>) -> ProviderFuture<'static, ()> {
        self.inner.abort()
    }
}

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

pub fn with_faux_provider(input: ContractInput, mode: FauxMode) -> ContractInput {
    let inner = input.provider;
    ContractInput { provider: Box::new(FauxProvider::new(inner, mode)), ..input }
}

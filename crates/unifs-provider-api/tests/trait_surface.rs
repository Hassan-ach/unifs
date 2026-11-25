//! specs/unifs-provider-api.md §11 micro-feature 11: trait surface.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use unifs_provider_api::{
    validate_credentials, validate_display_identifier, validate_mime_type, validate_object_name,
    validate_page_request, validate_upload_token, AccountInfo, AuthHost, ByteRange, CancelFlag,
    Capabilities, Clock, ConnectedAccount, DownloadBody, Error, ListPage, LocationKind, MimeType,
    ObjectInfo, ObjectName, PageRequest, ProviderChecksumAlg, ProviderFactory, ProviderFuture,
    ProviderId, ProviderObjectId, ProviderTimestamp, QuotaState, StorageProvider, UploadSession,
    UploadToken,
};
use unifs_support::validate_timestamp;
use unifs_types::Timestamp;

fn block_on<T>(future: impl Future<Output = T>) -> T {
    let mut context = Context::from_waker(Waker::noop());
    let mut future = Box::pin(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => continue,
        }
    }
}

struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> Result<Timestamp, unifs_support::Error> {
        validate_timestamp(0)
    }
}

#[derive(Clone)]
struct StubHost {
    cancel: CancelFlag,
}

impl StubHost {
    fn new() -> Self {
        Self { cancel: CancelFlag::new() }
    }
}

impl AuthHost for StubHost {
    fn open_url(&self, _url: &[u8]) -> Result<(), Error> {
        Ok(())
    }

    fn cancel_flag(&self) -> &CancelFlag {
        &self.cancel
    }

    fn clock(&self) -> &dyn Clock {
        &FixedClock
    }
}

fn object_info() -> ObjectInfo {
    let timestamp = ProviderTimestamp::from_provider_string("2026-01-01T00:00:00Z".to_owned());
    ObjectInfo {
        provider_object_id: b"object-id".to_vec(),
        name: b"object.bin".to_vec(),
        size: 4,
        created_at: timestamp.clone(),
        modified_at: timestamp,
        checksum: None,
    }
}

fn object_id() -> ProviderObjectId {
    ProviderObjectId::new("object-id".to_owned()).unwrap()
}

fn location_id() -> ProviderObjectId {
    ProviderObjectId::new("location-id".to_owned()).unwrap()
}

fn session() -> StubSession {
    StubSession { token: validate_upload_token(&[2]).unwrap(), offset: 0 }
}

struct StubSession {
    token: UploadToken,
    offset: u64,
}

impl UploadSession for StubSession {
    fn token(&self) -> &UploadToken {
        &self.token
    }

    fn confirmed_offset(&self) -> ProviderFuture<'_, u64> {
        Box::pin(async move { Ok(self.offset) })
    }

    fn send_piece<'a>(
        &'a mut self,
        offset: u64,
        piece: &'a [u8],
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, u64> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(Error::cancelled());
            }
            if offset != self.offset {
                return Err(Error::upload_offset_mismatch(self.offset, offset));
            }
            let length = u64::try_from(piece.len()).unwrap_or(u64::MAX);
            self.offset += length;
            Ok(self.offset)
        })
    }

    fn finish(self: Box<Self>) -> ProviderFuture<'static, ObjectInfo> {
        Box::pin(async move { Ok(object_info()) })
    }
}

struct StubBody {
    remaining: usize,
}

impl DownloadBody for StubBody {
    fn read_chunk<'a>(
        &'a mut self,
        max_len: u64,
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, Vec<u8>> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(Error::cancelled());
            }
            let take = usize::try_from(max_len).unwrap_or(usize::MAX).min(self.remaining);
            let bytes = vec![7u8; take];
            self.remaining -= take;
            Ok(bytes)
        })
    }
}

#[derive(Clone)]
struct StubProvider {
    network_calls: Arc<AtomicUsize>,
}

impl StubProvider {
    fn new(network_calls: Arc<AtomicUsize>) -> Self {
        Self { network_calls }
    }

    fn bump(&self) {
        self.network_calls.fetch_add(1, Ordering::SeqCst);
    }
}

impl StorageProvider for StubProvider {
    fn capabilities(&self) -> Result<Capabilities, Error> {
        Ok(Capabilities {
            piece_alignment: 1,
            checksum_algorithm: ProviderChecksumAlg::Md5,
            range_reads: true,
        })
    }

    fn account_info(&self) -> ProviderFuture<'_, AccountInfo> {
        Box::pin(async move {
            Ok(AccountInfo {
                display_identifier: validate_display_identifier("user@example.test")?,
                quota: QuotaState::Unlimited { used_bytes: 12 },
            })
        })
    }

    fn ensure_location(&self, _kind: LocationKind) -> ProviderFuture<'_, ProviderObjectId> {
        Box::pin(async move { Ok(location_id()) })
    }

    fn begin_upload(
        &self,
        _location_id: &ProviderObjectId,
        _name: &ObjectName,
        _total_size: u64,
        _mime: &MimeType,
    ) -> ProviderFuture<'_, Box<dyn UploadSession>> {
        let provider = self.clone();
        Box::pin(async move {
            provider.bump();
            Ok(Box::new(session()) as Box<dyn UploadSession>)
        })
    }

    fn resume_upload(&self, _token: &UploadToken) -> ProviderFuture<'_, Box<dyn UploadSession>> {
        Box::pin(async move { Ok(Box::new(session()) as Box<dyn UploadSession>) })
    }

    fn open_download(
        &self,
        _object_id: &ProviderObjectId,
        _range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn DownloadBody>> {
        Box::pin(async move { Ok(Box::new(StubBody { remaining: 4 }) as Box<dyn DownloadBody>) })
    }

    fn stat(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo> {
        Box::pin(async move { Ok(object_info()) })
    }

    fn find_by_name(
        &self,
        _location_id: &ProviderObjectId,
        _name: &ObjectName,
    ) -> ProviderFuture<'_, Vec<ObjectInfo>> {
        Box::pin(async move { Ok(vec![object_info()]) })
    }

    fn list_page<'a>(
        &'a self,
        _location_id: &'a ProviderObjectId,
        _request: &'a PageRequest,
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(Error::cancelled());
            }
            Ok(ListPage { items: vec![object_info()], next_token: None })
        })
    }

    fn delete_object(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ()> {
        let provider = self.clone();
        Box::pin(async move {
            provider.bump();
            Ok(())
        })
    }

    fn revoke(&self) -> ProviderFuture<'_, ()> {
        let provider = self.clone();
        Box::pin(async move {
            provider.bump();
            Ok(())
        })
    }
}

struct StubFactory {
    network_calls: Arc<AtomicUsize>,
}

impl StubFactory {
    fn new() -> Self {
        Self { network_calls: Arc::new(AtomicUsize::new(0)) }
    }

    fn calls(&self) -> usize {
        self.network_calls.load(Ordering::SeqCst)
    }
}

impl ProviderFactory for StubFactory {
    fn identify(&self) -> ProviderId {
        ProviderId::Gdrive
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        let provider = StubProvider::new(Arc::clone(&self.network_calls));
        Box::pin(async move {
            if host.cancel_flag().is_cancelled() {
                return Err(Error::cancelled());
            }
            provider.bump();
            Ok(ConnectedAccount {
                display_identifier: validate_display_identifier("user@example.test")?,
                credentials: validate_credentials(&[7])?,
                provider: Box::new(provider),
            })
        })
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, Error> {
        validate_credentials(credentials)?;
        Ok(Box::new(StubProvider::new(Arc::clone(&self.network_calls))))
    }
}

#[test]
fn trait_objects_support_all_non_cancelled_operations() {
    let factory: Box<dyn ProviderFactory> = Box::new(StubFactory::new());
    let host = StubHost::new();
    assert_eq!(factory.identify(), ProviderId::Gdrive);

    let flag = CancelFlag::new();
    assert!(!flag.is_cancelled());
    assert_eq!(format!("{flag:?}"), "CancelFlag");

    let account = block_on(factory.authorize(&host)).unwrap();
    assert_eq!(format!("{account:?}"), "ConnectedAccount");
    assert_eq!(account.display_identifier.as_str(), "user@example.test");
    assert_eq!(account.credentials.bytes(), &[7]);
    let provider: &dyn StorageProvider = account.provider.as_ref();

    assert_eq!(provider.capabilities().unwrap().piece_alignment, 1);
    assert_eq!(
        block_on(provider.account_info()).unwrap().quota,
        QuotaState::Unlimited { used_bytes: 12 }
    );
    let location = block_on(provider.ensure_location(LocationKind::Data)).unwrap();
    let name = validate_object_name(b"object.bin").unwrap();
    let mime = validate_mime_type(b"application/octet-stream").unwrap();
    let request = validate_page_request(1, None).unwrap();

    assert_eq!(block_on(provider.stat(&object_id())).unwrap().size, 4);
    assert_eq!(block_on(provider.find_by_name(&location, &name)).unwrap().len(), 1);
    assert_eq!(
        block_on(provider.list_page(&location, &request, &host.cancel)).unwrap().items.len(),
        1
    );

    let mut upload = block_on(provider.begin_upload(&location, &name, 4, &mime)).unwrap();
    assert_eq!(upload.token().bytes(), &[2]);
    assert_eq!(block_on(upload.confirmed_offset()).unwrap(), 0);
    assert_eq!(block_on(upload.send_piece(0, &[1, 2, 3, 4], &host.cancel)).unwrap(), 4);
    assert_eq!(block_on(upload.finish()).unwrap().size, 4);

    let resumed = block_on(provider.resume_upload(&validate_upload_token(&[2]).unwrap())).unwrap();
    assert_eq!(resumed.token().bytes(), &[2]);

    let mut body =
        block_on(provider.open_download(&object_id(), Some(ByteRange { start: 0, max_len: 2 })))
            .unwrap();
    assert_eq!(block_on(body.read_chunk(2, &host.cancel)).unwrap().len(), 2);

    block_on(provider.delete_object(&object_id())).unwrap();
    block_on(provider.revoke()).unwrap();
}

#[test]
fn preset_cancel_flag_blocks_authorize_send_read_and_list() {
    let factory = StubFactory::new();
    let host = StubHost::new();
    host.cancel.set();

    let authorize_error = block_on(factory.authorize(&host)).unwrap_err();
    assert_eq!(authorize_error.code(), "provider.cancelled");
    assert_eq!(factory.calls(), 0, "authorize must return before any network call");

    let provider = StubProvider::new(Arc::clone(&factory.network_calls));
    let mut upload = Box::new(session()) as Box<dyn UploadSession>;
    let send_error = block_on(upload.send_piece(0, &[1], &host.cancel)).unwrap_err();
    assert_eq!(send_error.code(), "provider.cancelled");

    let mut body = Box::new(StubBody { remaining: 4 }) as Box<dyn DownloadBody>;
    let read_error = block_on(body.read_chunk(1, &host.cancel)).unwrap_err();
    assert_eq!(read_error.code(), "provider.cancelled");

    let request = validate_page_request(1, None).unwrap();
    let list_error =
        block_on(provider.list_page(&location_id(), &request, &host.cancel)).unwrap_err();
    assert_eq!(list_error.code(), "provider.cancelled");
}

#[test]
fn restore_is_local_and_does_not_call_network() {
    let factory = StubFactory::new();
    let provider = factory.restore(&[1]).unwrap();
    assert_eq!(factory.calls(), 0, "restore must not call the network counter");
    assert!(provider.capabilities().unwrap().range_reads);
}

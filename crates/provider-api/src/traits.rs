use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use support::Clock;
use types::ProviderId;

use crate::{
    ByteRange, Capabilities, Credentials, DisplayIdentifier, Error, ListPage, MimeType, ObjectInfo,
    ObjectName, PageRequest, ProviderObjectId, QuotaState, UploadToken,
};

pub type ProviderFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

#[derive(Clone, Default)]
pub struct CancelFlag {
    cancelled: Arc<AtomicBool>,
}

impl CancelFlag {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

impl std::fmt::Debug for CancelFlag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CancelFlag")
    }
}

pub trait AuthHost: Send + Sync {
    fn open_url(&self, url: &[u8]) -> Result<(), Error>;

    fn cancel_flag(&self) -> &CancelFlag;

    fn clock(&self) -> &dyn Clock;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountInfo {
    pub display_identifier: DisplayIdentifier,
    pub quota: QuotaState,
}

pub struct ConnectedAccount {
    pub display_identifier: DisplayIdentifier,
    pub credentials: Credentials,
    pub provider: Box<dyn StorageProvider>,
}

impl std::fmt::Debug for ConnectedAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ConnectedAccount")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LocationKind {
    Data,
    Vault,
    Recovery,
}

pub trait CredentialUpdate: Send + Sync {
    fn update(&self, credentials: &[u8]) -> Result<(), Error>;
}

impl<F> CredentialUpdate for F
where
    F: Fn(&[u8]) -> Result<(), Error> + Send + Sync,
{
    fn update(&self, credentials: &[u8]) -> Result<(), Error> {
        self(credentials)
    }
}

pub trait ProviderFactory: Send + Sync {
    fn identify(&self) -> ProviderId;

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount>;

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, Error>;

    fn restore_with_credential_update(
        &self,
        credentials: &[u8],
        update: Option<Arc<dyn CredentialUpdate>>,
    ) -> Result<Box<dyn StorageProvider>, Error> {
        let _ = update;
        self.restore(credentials)
    }
}

pub trait StorageProvider: Send + Sync {
    fn capabilities(&self) -> Result<Capabilities, Error>;

    fn account_info(&self) -> ProviderFuture<'_, AccountInfo>;

    fn ensure_location(&self, kind: LocationKind) -> ProviderFuture<'_, ProviderObjectId>;

    fn begin_upload<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        name: &'a ObjectName,
        total_size: u64,
        mime: &'a MimeType,
    ) -> ProviderFuture<'a, Box<dyn UploadSession>>;

    fn resume_upload(&self, token: &UploadToken) -> ProviderFuture<'_, Box<dyn UploadSession>>;

    fn open_download(
        &self,
        object_id: &ProviderObjectId,
        range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn DownloadBody>>;

    fn stat(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo>;

    fn find_by_name(
        &self,
        location_id: &ProviderObjectId,
        name: &ObjectName,
    ) -> ProviderFuture<'_, Vec<ObjectInfo>>;

    fn list_page<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        request: &'a PageRequest,
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage>;

    fn delete_object(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ()>;

    fn revoke(&self) -> ProviderFuture<'_, ()>;
}

pub trait UploadSession: Send {
    fn token(&self) -> &UploadToken;

    fn confirmed_offset(&self) -> ProviderFuture<'_, u64>;

    fn send_piece<'a>(
        &'a mut self,
        offset: u64,
        piece: &'a [u8],
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, u64>;

    fn finish(self: Box<Self>) -> ProviderFuture<'static, ObjectInfo>;

    fn abort(self: Box<Self>) -> ProviderFuture<'static, ()>;
}

pub trait DownloadBody: Send {
    fn read_chunk<'a>(
        &'a mut self,
        max_len: u64,
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, Vec<u8>>;
}

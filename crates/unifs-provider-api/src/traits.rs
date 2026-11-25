//! Provider ports and their in-memory results (specs/unifs-provider-api.md §§4.4–4.8).

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use unifs_support::Clock;
use unifs_types::ProviderId;

use crate::{
    ByteRange, Capabilities, Credentials, DisplayIdentifier, Error, ListPage, MimeType, ObjectInfo,
    ObjectName, PageRequest, ProviderObjectId, QuotaState, UploadToken,
};

/// Boxed provider future. No runtime-specific future type appears in this crate.
pub type ProviderFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

/// A cancellation signal shared by the caller and one provider operation (spec §4.4).
#[derive(Clone, Default)]
pub struct CancelFlag {
    cancelled: Arc<AtomicBool>,
}

impl CancelFlag {
    /// Creates an uncancelled flag.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Requests cancellation. This is observable through [`Self::is_cancelled`].
    pub fn set(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    /// Returns whether the user has aborted the operation.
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

/// Services lent to a provider only while authorization runs (spec §4.4).
pub trait AuthHost: Send + Sync {
    /// Asks the system browser to open a validated authorization URL.
    fn open_url(&self, url: &[u8]) -> Result<(), Error>;

    /// The flag the caller can set to abort authorization.
    fn cancel_flag(&self) -> &CancelFlag;

    /// The factory's clock, not a second time source.
    fn clock(&self) -> &dyn Clock;
}

/// Remote account label and current quota (spec §5.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountInfo {
    pub display_identifier: DisplayIdentifier,
    pub quota: QuotaState,
}

/// What authorization returns: label, opaque bytes, and a working provider (spec §5.6).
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

/// Managed location kinds (spec §5.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LocationKind {
    Data,
    Vault,
    Recovery,
}

/// One provider kind's factory (spec §4.5).
pub trait ProviderFactory: Send + Sync {
    /// The provider identifier; `gdrive` in v1.
    fn identify(&self) -> ProviderId;

    /// Runs the whole authorization flow using the lent host services.
    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount>;

    /// Rebuilds a provider from saved credentials without network access.
    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, Error>;
}

/// A connected account's remote operations (spec §4.6).
pub trait StorageProvider: Send + Sync {
    /// Reports the current remote capabilities.
    fn capabilities(&self) -> Result<Capabilities, Error>;

    /// Reads the current display label and quota from the provider.
    fn account_info(&self) -> ProviderFuture<'_, AccountInfo>;

    /// Ensures the managed folder for one kind exists and returns its id.
    fn ensure_location(&self, kind: LocationKind) -> ProviderFuture<'_, ProviderObjectId>;

    /// Starts a resumable upload of a known size and name.
    fn begin_upload<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        name: &'a ObjectName,
        total_size: u64,
        mime: &'a MimeType,
    ) -> ProviderFuture<'a, Box<dyn UploadSession>>;

    /// Reopens an upload session from a persisted token.
    fn resume_upload(&self, token: &UploadToken) -> ProviderFuture<'_, Box<dyn UploadSession>>;

    /// Opens a body for the planned object window.
    fn open_download(
        &self,
        object_id: &ProviderObjectId,
        range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn DownloadBody>>;

    /// Reads the current metadata for one object.
    fn stat(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo>;

    /// Returns every current object with the given name in one location.
    fn find_by_name(
        &self,
        location_id: &ProviderObjectId,
        name: &ObjectName,
    ) -> ProviderFuture<'_, Vec<ObjectInfo>>;

    /// Reads one page of the objects in one location.
    fn list_page<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        request: &'a PageRequest,
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage>;

    /// Permanently deletes one object.
    fn delete_object(&self, object_id: &ProviderObjectId) -> ProviderFuture<'_, ()>;

    /// Removes remote authorization while leaving objects in place.
    fn revoke(&self) -> ProviderFuture<'_, ()>;
}

/// One resumable upload (spec §4.7). Mutating calls cannot overlap through this surface.
pub trait UploadSession: Send {
    /// The opaque token the caller persists for resume.
    fn token(&self) -> &UploadToken;

    /// The provider's durable byte count for this session.
    fn confirmed_offset(&self) -> ProviderFuture<'_, u64>;

    /// Sends one piece at the confirmed offset.
    fn send_piece<'a>(
        &'a mut self,
        offset: u64,
        piece: &'a [u8],
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, u64>;

    /// Completes the upload and consumes the session.
    fn finish(self: Box<Self>) -> ProviderFuture<'static, ObjectInfo>;
}

/// One planned download body (spec §4.8). Reads cannot overlap through this surface.
pub trait DownloadBody: Send {
    /// Reads at most `max_len` bytes from the planned window.
    fn read_chunk<'a>(
        &'a mut self,
        max_len: u64,
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, Vec<u8>>;
}

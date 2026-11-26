//! `StorageProvider` implementation for the in-memory mock (spec §4.3).
//!
//! Micro-features fill one operation at a time in the order of spec §11.

use unifs_provider_api::{
    AccountInfo, ByteRange, CancelFlag, Capabilities, DownloadBody, Error, ListPage, LocationKind,
    MimeType, ObjectInfo, ObjectName, PageRequest, ProviderFuture, ProviderObjectId,
    StorageProvider, UploadSession, UploadToken,
};

use crate::support::ready;

/// A provider bound to one authorized account (spec §6.1).
pub(crate) struct MockProvider;

impl StorageProvider for MockProvider {
    fn capabilities(&self) -> Result<Capabilities, Error> {
        Err(Error::internal())
    }

    fn account_info(&self) -> ProviderFuture<'_, AccountInfo> {
        ready(Err(Error::internal()))
    }

    fn ensure_location(&self, _kind: LocationKind) -> ProviderFuture<'_, ProviderObjectId> {
        ready(Err(Error::internal()))
    }

    fn begin_upload<'a>(
        &'a self,
        _location_id: &'a ProviderObjectId,
        _name: &'a ObjectName,
        _total_size: u64,
        _mime: &'a MimeType,
    ) -> ProviderFuture<'a, Box<dyn UploadSession>> {
        ready(Err(Error::internal()))
    }

    fn resume_upload(&self, _token: &UploadToken) -> ProviderFuture<'_, Box<dyn UploadSession>> {
        ready(Err(Error::internal()))
    }

    fn open_download(
        &self,
        _object_id: &ProviderObjectId,
        _range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn DownloadBody>> {
        ready(Err(Error::internal()))
    }

    fn stat(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo> {
        ready(Err(Error::internal()))
    }

    fn find_by_name(
        &self,
        _location_id: &ProviderObjectId,
        _name: &ObjectName,
    ) -> ProviderFuture<'_, Vec<ObjectInfo>> {
        ready(Err(Error::internal()))
    }

    fn list_page<'a>(
        &'a self,
        _location_id: &'a ProviderObjectId,
        _request: &'a PageRequest,
        _cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage> {
        ready(Err(Error::internal()))
    }

    fn delete_object(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ()> {
        ready(Err(Error::internal()))
    }

    fn revoke(&self) -> ProviderFuture<'_, ()> {
        ready(Err(Error::internal()))
    }
}

use std::sync::Arc;

use unifs_provider_api::{
    AccountInfo, ByteRange, CancelFlag, Capabilities, DownloadBody, Error, ListPage, LocationKind,
    MimeType, ObjectInfo, ObjectName, PageRequest, ProviderChecksumAlg, ProviderFuture,
    ProviderObjectId, StorageProvider, UploadSession, UploadToken,
};

use crate::auth::Auth;
use crate::config::GDRIVE_PIECE_ALIGNMENT;

pub(crate) struct GDriveProvider {
    auth: Arc<Auth>,
}

impl GDriveProvider {
    pub(crate) fn new(auth: Arc<Auth>) -> Self {
        Self { auth }
    }
}

impl StorageProvider for GDriveProvider {
    fn capabilities(&self) -> Result<Capabilities, Error> {
        self.auth.require_access()?;
        Ok(Capabilities {
            piece_alignment: GDRIVE_PIECE_ALIGNMENT,
            checksum_algorithm: ProviderChecksumAlg::Md5,
            range_reads: true,
        })
    }

    fn account_info(&self) -> ProviderFuture<'_, AccountInfo> {
        Box::pin(async { Err(Error::internal()) })
    }

    fn ensure_location(&self, _kind: LocationKind) -> ProviderFuture<'_, ProviderObjectId> {
        Box::pin(async { Err(Error::internal()) })
    }

    fn begin_upload<'a>(
        &'a self,
        _location_id: &'a ProviderObjectId,
        _name: &'a ObjectName,
        _total_size: u64,
        _mime: &'a MimeType,
    ) -> ProviderFuture<'a, Box<dyn UploadSession>> {
        Box::pin(async { Err(Error::internal()) })
    }

    fn resume_upload(&self, _token: &UploadToken) -> ProviderFuture<'_, Box<dyn UploadSession>> {
        Box::pin(async { Err(Error::internal()) })
    }

    fn open_download(
        &self,
        _object_id: &ProviderObjectId,
        _range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn DownloadBody>> {
        Box::pin(async { Err(Error::internal()) })
    }

    fn stat(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo> {
        Box::pin(async { Err(Error::internal()) })
    }

    fn find_by_name(
        &self,
        _location_id: &ProviderObjectId,
        _name: &ObjectName,
    ) -> ProviderFuture<'_, Vec<ObjectInfo>> {
        Box::pin(async { Err(Error::internal()) })
    }

    fn list_page<'a>(
        &'a self,
        _location_id: &'a ProviderObjectId,
        _request: &'a PageRequest,
        _cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage> {
        Box::pin(async { Err(Error::internal()) })
    }

    fn delete_object(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ()> {
        Box::pin(async { Err(Error::internal()) })
    }

    fn revoke(&self) -> ProviderFuture<'_, ()> {
        Box::pin(async { Err(Error::internal()) })
    }
}

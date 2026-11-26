//! `StorageProvider` implementation for the in-memory mock (spec §4.3).
//!
//! Micro-features fill one operation at a time in the order of spec §11.

use unifs_provider_api::{
    AccountInfo, ByteRange, CancelFlag, Capabilities, DownloadBody, Error, ListPage, LocationKind,
    MimeType, ObjectInfo, ObjectName, PageRequest, ProviderChecksumAlg, ProviderFuture,
    ProviderObjectId, StorageProvider, UploadSession, UploadToken,
};

use crate::factory::MockFactory;
use crate::support::ready;

/// A provider bound to one authorized account (spec §6.1).
pub(crate) struct MockProvider {
    pub(crate) factory: MockFactory,
    pub(crate) account: u64,
}

impl MockProvider {
    pub(crate) fn new(factory: MockFactory, account: u64) -> Self {
        Self { factory, account }
    }
}

impl StorageProvider for MockProvider {
    fn capabilities(&self) -> Result<Capabilities, Error> {
        let state = self.factory.lock()?;
        if state.account(self.account).is_none() {
            return Err(Error::internal());
        }
        Ok(Capabilities {
            piece_alignment: state.alignment,
            checksum_algorithm: ProviderChecksumAlg::Md5,
            range_reads: state.range_reads,
        })
    }

    fn account_info(&self) -> ProviderFuture<'_, AccountInfo> {
        let result = self.factory.lock().and_then(|state| {
            let account = state.account(self.account).ok_or_else(Error::internal)?;
            Ok(AccountInfo {
                display_identifier: account.display_identifier.clone(),
                quota: account.quota,
            })
        });
        ready(result)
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

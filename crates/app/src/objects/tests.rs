use provider_api::{
    AccountInfo, ByteRange, Capabilities, Error as ProviderError, ListPage, LocationKind,
    ObjectName, ProviderChecksumAlg, ProviderFuture, UploadSession, UploadToken,
};
use types::ErrorKind;

use super::*;

struct EndlessPages;

impl EndlessPages {
    fn unreachable_provider<T>() -> ProviderFuture<'static, T> {
        Box::pin(async { Err(ProviderError::internal()) })
    }
}

impl StorageProvider for EndlessPages {
    fn capabilities(&self) -> Result<Capabilities, ProviderError> {
        Ok(Capabilities {
            piece_alignment: 1,
            checksum_algorithm: ProviderChecksumAlg::Md5,
            range_reads: false,
        })
    }

    fn account_info(&self) -> ProviderFuture<'_, AccountInfo> {
        Self::unreachable_provider()
    }

    fn ensure_location(&self, _kind: LocationKind) -> ProviderFuture<'_, ProviderObjectId> {
        Self::unreachable_provider()
    }

    fn begin_upload<'a>(
        &'a self,
        _location_id: &'a ProviderObjectId,
        _name: &'a ObjectName,
        _total_size: u64,
        _mime: &'a MimeType,
    ) -> ProviderFuture<'a, Box<dyn UploadSession>> {
        Self::unreachable_provider()
    }

    fn resume_upload(&self, _token: &UploadToken) -> ProviderFuture<'_, Box<dyn UploadSession>> {
        Self::unreachable_provider()
    }

    fn open_download(
        &self,
        _object_id: &ProviderObjectId,
        _range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn provider_api::DownloadBody>> {
        Self::unreachable_provider()
    }

    fn stat(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo> {
        Self::unreachable_provider()
    }

    fn find_by_name(
        &self,
        _location_id: &ProviderObjectId,
        _name: &ObjectName,
    ) -> ProviderFuture<'_, Vec<ObjectInfo>> {
        Self::unreachable_provider()
    }

    fn list_page<'a>(
        &'a self,
        _location_id: &'a ProviderObjectId,
        _request: &'a PageRequest,
        _cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage> {
        Box::pin(async { Ok(ListPage { items: Vec::new(), next_token: Some("more".to_owned()) }) })
    }

    fn delete_object(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ()> {
        Self::unreachable_provider()
    }

    fn revoke(&self) -> ProviderFuture<'_, ()> {
        Self::unreachable_provider()
    }
}

#[tokio::test]
async fn an_endless_listing_stops_at_the_page_cap_with_a_bug_error() {
    let location = ProviderObjectId::parse_bytes(b"location").expect("identifier");
    let error = list_all(&EndlessPages, &location).await.expect_err("the cap must stop the loop");
    assert_eq!(error.code(), "provider.internal");
    assert_eq!(error.kind(), ErrorKind::Bug);
}

use provider_api::{
    AccountInfo, ByteRange, CancelFlag, Capabilities, DownloadBody, Error as ProviderError,
    ListPage, LocationKind, MimeType, ObjectInfo, ObjectName, ProviderChecksumAlg, ProviderFuture,
    UploadSession, UploadToken,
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

struct LimitBody {
    bytes: Vec<u8>,
    offset: usize,
}

impl Clone for LimitBody {
    fn clone(&self) -> Self {
        Self { bytes: self.bytes.clone(), offset: self.offset }
    }
}

impl DownloadBody for LimitBody {
    fn read_chunk<'a>(
        &'a mut self,
        max_len: u64,
        _cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, Vec<u8>> {
        let len = usize::try_from(max_len).unwrap_or(usize::MAX);
        let out = if self.offset >= self.bytes.len() {
            Vec::new()
        } else {
            let end = self.offset.saturating_add(len).min(self.bytes.len());
            let slice = self.bytes[self.offset..end].to_vec();
            self.offset = end;
            slice
        };
        Box::pin(async move { Ok(out) })
    }
}

impl StorageProvider for LimitBody {
    fn capabilities(&self) -> Result<Capabilities, ProviderError> {
        Ok(Capabilities {
            piece_alignment: 1,
            checksum_algorithm: ProviderChecksumAlg::Md5,
            range_reads: false,
        })
    }

    fn account_info(&self) -> ProviderFuture<'_, AccountInfo> {
        Box::pin(async { Err(ProviderError::internal()) })
    }

    fn ensure_location(&self, _kind: LocationKind) -> ProviderFuture<'_, ProviderObjectId> {
        Box::pin(async { Err(ProviderError::internal()) })
    }

    fn begin_upload<'a>(
        &'a self,
        _location_id: &'a ProviderObjectId,
        _name: &'a ObjectName,
        _total_size: u64,
        _mime: &'a MimeType,
    ) -> ProviderFuture<'a, Box<dyn UploadSession>> {
        Box::pin(async { Err(ProviderError::internal()) })
    }

    fn resume_upload(&self, _token: &UploadToken) -> ProviderFuture<'_, Box<dyn UploadSession>> {
        Box::pin(async { Err(ProviderError::internal()) })
    }

    fn open_download(
        &self,
        _object_id: &ProviderObjectId,
        _range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn provider_api::DownloadBody>> {
        Box::pin(async { Ok(Box::new(self.clone()) as Box<dyn DownloadBody>) })
    }

    fn stat(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo> {
        Box::pin(async { Err(ProviderError::internal()) })
    }

    fn find_by_name(
        &self,
        _location_id: &ProviderObjectId,
        _name: &ObjectName,
    ) -> ProviderFuture<'_, Vec<ObjectInfo>> {
        Box::pin(async { Err(ProviderError::internal()) })
    }

    fn list_page<'a>(
        &'a self,
        _location_id: &'a ProviderObjectId,
        _request: &'a PageRequest,
        _cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage> {
        Box::pin(async { Err(ProviderError::internal()) })
    }

    fn delete_object(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ()> {
        Box::pin(async { Err(ProviderError::internal()) })
    }

    fn revoke(&self) -> ProviderFuture<'_, ()> {
        Box::pin(async { Err(ProviderError::internal()) })
    }
}

#[tokio::test]
async fn a_download_that_would_exceed_max_bytes_fails_before_full_body_is_read() {
    let id = ProviderObjectId::parse_bytes(b"object").expect("identifier");
    let body = LimitBody { bytes: vec![0u8; 1000], offset: 0 };
    let _ = body;
    let provider = LimitBody { bytes: vec![0u8; 1000], offset: 0 };
    let error =
        download_object(&provider, &id, 500).await.expect_err("size limit must be enforced");
    assert_eq!(error.code(), "app.vault.too_large");
}

#[tokio::test]
async fn a_download_within_max_bytes_succeeds() {
    let id = ProviderObjectId::parse_bytes(b"object").expect("identifier");
    let provider = LimitBody { bytes: vec![42u8; 100], offset: 0 };
    let bytes = download_object(&provider, &id, 500).await.expect("download within limit");
    assert_eq!(bytes.len(), 100);
    assert!(bytes.iter().all(|b| *b == 42));
}

#[tokio::test]
async fn an_endless_listing_stops_at_the_page_cap_with_a_bug_error() {
    let location = ProviderObjectId::parse_bytes(b"location").expect("identifier");
    let error = list_all(&EndlessPages, &location).await.expect_err("the cap must stop the loop");
    assert_eq!(error.code(), "provider.internal");
    assert_eq!(error.kind(), ErrorKind::Bug);
}

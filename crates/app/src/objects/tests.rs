use std::sync::atomic::{AtomicUsize, Ordering};

use provider_api::{
    AccountInfo, ByteRange, CancelFlag, Capabilities, DownloadBody, Error as ProviderError,
    ListPage, LocationKind, MimeType, ObjectInfo, ObjectName, ProviderChecksumAlg, ProviderFuture,
    ProviderTimestamp, UploadSession, UploadToken,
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

struct CountingList {
    objects: Vec<ObjectInfo>,
    calls: Arc<AtomicUsize>,
}

impl StorageProvider for CountingList {
    fn capabilities(&self) -> Result<Capabilities, ProviderError> {
        EndlessPages.capabilities()
    }

    fn account_info(&self) -> ProviderFuture<'_, AccountInfo> {
        EndlessPages::unreachable_provider()
    }

    fn ensure_location(&self, _kind: LocationKind) -> ProviderFuture<'_, ProviderObjectId> {
        EndlessPages::unreachable_provider()
    }

    fn begin_upload<'a>(
        &'a self,
        _location_id: &'a ProviderObjectId,
        _name: &'a ObjectName,
        _total_size: u64,
        _mime: &'a MimeType,
    ) -> ProviderFuture<'a, Box<dyn UploadSession>> {
        EndlessPages::unreachable_provider()
    }

    fn resume_upload(&self, _token: &UploadToken) -> ProviderFuture<'_, Box<dyn UploadSession>> {
        EndlessPages::unreachable_provider()
    }

    fn open_download(
        &self,
        _object_id: &ProviderObjectId,
        _range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn provider_api::DownloadBody>> {
        EndlessPages::unreachable_provider()
    }

    fn stat(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo> {
        EndlessPages::unreachable_provider()
    }

    fn find_by_name(
        &self,
        _location_id: &ProviderObjectId,
        _name: &ObjectName,
    ) -> ProviderFuture<'_, Vec<ObjectInfo>> {
        EndlessPages::unreachable_provider()
    }

    fn list_page<'a>(
        &'a self,
        _location_id: &'a ProviderObjectId,
        _request: &'a PageRequest,
        _cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let items = self.objects.clone();
        Box::pin(async move { Ok(ListPage { items, next_token: None }) })
    }

    fn delete_object(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ()> {
        EndlessPages::unreachable_provider()
    }

    fn revoke(&self) -> ProviderFuture<'_, ()> {
        EndlessPages::unreachable_provider()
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

fn object(name: &str, id: &str, created_at: &str) -> ObjectInfo {
    let stamp = ProviderTimestamp::from_provider_string(created_at.to_owned());
    ObjectInfo {
        provider_object_id: id.as_bytes().to_vec(),
        name: name.as_bytes().to_vec(),
        size: 1,
        created_at: stamp.clone(),
        modified_at: stamp,
        checksum: None,
    }
}

fn fixture_objects() -> Vec<ObjectInfo> {
    vec![
        object("change-00000000000000000005-0a0b0c0d", "change-object", "2026-01-01T00:00:05Z"),
        object("snapshot-00000000000000000003", "snapshot-three", "2026-01-01T00:00:03Z"),
        object("snapshot-00000000000000000004", "snapshot-four-late", "2026-01-01T00:00:09Z"),
        object("snapshot-00000000000000000004", "snapshot-four-early", "2026-01-01T00:00:04Z"),
        object("envelope-00000000000000000002", "envelope-object", "2026-01-01T00:00:02Z"),
    ]
}

fn counting_store(objects: &[ObjectInfo]) -> (VaultStore, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let provider = CountingList { objects: objects.to_vec(), calls: Arc::clone(&calls) };
    let store = VaultStore {
        provider: Arc::new(provider),
        vault_location: ProviderObjectId::parse_bytes(b"vault").expect("vault id"),
        recovery_location: ProviderObjectId::parse_bytes(b"recovery").expect("recovery id"),
        max_object_bytes: 1024,
    };
    (store, calls)
}

#[tokio::test]
async fn sync_candidates_lists_the_vault_once_and_matches_separate_listings() {
    let objects = fixture_objects();
    let (store, calls) = counting_store(&objects);
    let (records, snapshots) = store.sync_candidates().await.expect("combined candidates");
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let (record_store, _) = counting_store(&objects);
    assert_eq!(records, record_store.change_records().await.expect("change records"));

    let (snapshot_store, _) = counting_store(&objects);
    assert_eq!(snapshots, snapshot_store.snapshots().await.expect("snapshots"));

    assert_eq!(records.len(), 1);
    assert_eq!(records[0].object.provider_object_id.as_slice(), b"change-object".as_slice());

    let snapshot_order: Vec<&[u8]> =
        snapshots.iter().map(|(_, object)| object.provider_object_id.as_slice()).collect();
    assert_eq!(
        snapshot_order,
        vec![
            b"snapshot-four-early".as_slice(),
            b"snapshot-four-late".as_slice(),
            b"snapshot-three".as_slice()
        ]
    );
}

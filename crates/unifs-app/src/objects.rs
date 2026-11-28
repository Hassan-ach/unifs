use std::sync::Arc;

use unifs_crypto::{ContainerHeader, CONTAINER_HEADER_LEN};
use unifs_provider_api::{
    ByteRange, CancelFlag, MimeType, ObjectInfo, ObjectName, PageRequest, ProviderObjectId,
    StorageProvider,
};
use unifs_sync::{
    change_record_candidate, envelope_candidate, EnvelopeCandidate, RevisionCandidate,
};
use unifs_types::KeyVersion;
use unifs_vault::SnapshotObjectName;

use crate::error::AppError;

const PAGE_SIZE: u64 = 1000;
const READ_CHUNK: u64 = 8 * 1024 * 1024;

#[derive(Clone)]
pub(crate) struct VaultStore {
    pub provider: Arc<dyn StorageProvider>,
    pub vault_location: ProviderObjectId,
    pub recovery_location: ProviderObjectId,
    pub max_object_bytes: usize,
}

impl VaultStore {
    pub(crate) async fn upload_vault_object(
        &self,
        name: &str,
        bytes: &[u8],
    ) -> Result<ObjectInfo, AppError> {
        upload_object(&*self.provider, &self.vault_location, name, bytes).await
    }

    pub(crate) async fn upload_recovery_object(
        &self,
        name: &str,
        bytes: &[u8],
    ) -> Result<ObjectInfo, AppError> {
        upload_object(&*self.provider, &self.recovery_location, name, bytes).await
    }

    pub(crate) async fn download(&self, object: &ObjectInfo) -> Result<Vec<u8>, AppError> {
        let id =
            ProviderObjectId::parse_bytes(&object.provider_object_id).map_err(AppError::Types)?;
        download_object(&*self.provider, &id, self.max_object_bytes).await
    }

    pub(crate) async fn list_vault(&self) -> Result<Vec<ObjectInfo>, AppError> {
        list_all(&*self.provider, &self.vault_location).await
    }

    pub(crate) async fn list_recovery(&self) -> Result<Vec<ObjectInfo>, AppError> {
        list_all(&*self.provider, &self.recovery_location).await
    }

    pub(crate) async fn find_recovery(&self, lookup: &str) -> Result<Option<ObjectInfo>, AppError> {
        Ok(self.find_recovery_all(lookup).await?.into_iter().next())
    }

    pub(crate) async fn find_recovery_all(
        &self,
        lookup: &str,
    ) -> Result<Vec<ObjectInfo>, AppError> {
        let name = ObjectName::from_bytes(lookup.as_bytes()).map_err(AppError::Provider)?;
        Ok(self.provider.find_by_name(&self.recovery_location, &name).await?)
    }

    pub(crate) async fn delete(&self, object: &ObjectInfo) -> Result<(), AppError> {
        let id =
            ProviderObjectId::parse_bytes(&object.provider_object_id).map_err(AppError::Types)?;
        self.provider.delete_object(&id).await?;
        Ok(())
    }

    pub(crate) async fn envelopes(&self) -> Result<Vec<EnvelopeCandidate>, AppError> {
        let mut candidates = Vec::new();
        for object in self.list_vault().await? {
            if let Ok(candidate) = envelope_candidate(&object) {
                candidates.push(candidate);
            }
        }
        Ok(candidates)
    }

    pub(crate) async fn delete_envelopes_except(
        &self,
        keep: unifs_types::EnvelopeRevision,
    ) -> Result<(), AppError> {
        for candidate in self.envelopes().await? {
            if candidate.name.revision() != keep {
                self.delete(&candidate.object).await?;
            }
        }
        Ok(())
    }

    pub(crate) async fn snapshots(
        &self,
    ) -> Result<Vec<(SnapshotObjectName, ObjectInfo)>, AppError> {
        let mut snapshots = Vec::new();
        for object in self.list_vault().await? {
            let Ok(text) = std::str::from_utf8(&object.name) else {
                continue;
            };
            if let Ok(name) = SnapshotObjectName::parse(text) {
                snapshots.push((name, object));
            }
        }
        snapshots.sort_by(|left, right| {
            right
                .0
                .revision()
                .cmp(&left.0.revision())
                .then_with(|| left.1.created_at.cmp(&right.1.created_at))
                .then_with(|| left.1.provider_object_id.cmp(&right.1.provider_object_id))
        });
        Ok(snapshots)
    }

    pub(crate) async fn change_records(&self) -> Result<Vec<RevisionCandidate>, AppError> {
        let mut candidates = Vec::new();
        for object in self.list_vault().await? {
            if let Ok(candidate) = change_record_candidate(&object) {
                candidates.push(candidate);
            }
        }
        Ok(candidates)
    }

    pub(crate) async fn latest_snapshot_key_version(&self) -> Result<Option<KeyVersion>, AppError> {
        let snapshots = self.snapshots().await?;
        let Some(top_revision) = snapshots.first().map(|(name, _)| name.revision()) else {
            return Ok(None);
        };
        let newest = snapshots.iter().filter(|(name, _)| name.revision() == top_revision).max_by(
            |(_, left), (_, right)| {
                left.created_at
                    .cmp(&right.created_at)
                    .then_with(|| left.provider_object_id.cmp(&right.provider_object_id))
            },
        );
        let Some((_, object)) = newest else {
            return Ok(None);
        };
        let id =
            ProviderObjectId::parse_bytes(&object.provider_object_id).map_err(AppError::Types)?;
        let mut body = self
            .provider
            .open_download(&id, Some(ByteRange { start: 0, max_len: CONTAINER_HEADER_LEN as u64 }))
            .await?;
        let mut header_bytes = Vec::new();
        while header_bytes.len() < CONTAINER_HEADER_LEN {
            let chunk = body.read_chunk(CONTAINER_HEADER_LEN as u64, &CancelFlag::new()).await?;
            if chunk.is_empty() {
                break;
            }
            header_bytes.extend_from_slice(&chunk);
        }
        let header = ContainerHeader::decode(&header_bytes)?;
        Ok(Some(header.key_version()))
    }

    pub(crate) async fn publish_envelope(
        &self,
        expected: &str,
        bytes: &[u8],
    ) -> Result<Vec<u8>, AppError> {
        let uploaded = self.upload_vault_object(expected, bytes).await?;
        let listed = self.envelopes().await?;
        let selected = unifs_sync::select_envelope(&listed).ok_or(AppError::EnvelopeConflict)?;
        if selected.object.provider_object_id == uploaded.provider_object_id {
            Ok(uploaded.provider_object_id)
        } else {
            self.delete(&uploaded).await?;
            Err(AppError::EnvelopeConflict)
        }
    }
}

pub(crate) async fn upload_object(
    provider: &dyn StorageProvider,
    location: &ProviderObjectId,
    name: &str,
    bytes: &[u8],
) -> Result<ObjectInfo, AppError> {
    let object_name = ObjectName::from_bytes(name.as_bytes()).map_err(AppError::Provider)?;
    let mime = MimeType::from_bytes(b"application/octet-stream").map_err(AppError::Provider)?;
    let cancel = CancelFlag::new();
    Ok(unifs_sync::upload_object(provider, location, &object_name, bytes, &mime, &cancel).await?)
}

pub(crate) async fn download_object(
    provider: &dyn StorageProvider,
    id: &ProviderObjectId,
    max_bytes: usize,
) -> Result<Vec<u8>, AppError> {
    let cancel = CancelFlag::new();
    let mut body = provider.open_download(id, None).await?;
    let mut bytes = Vec::new();
    loop {
        let chunk = body.read_chunk(READ_CHUNK, &cancel).await?;
        if chunk.is_empty() {
            return Ok(bytes);
        }
        bytes.extend_from_slice(&chunk);
        if bytes.len() > max_bytes {
            return Err(AppError::VaultCorrupt);
        }
    }
}

pub(crate) async fn list_all(
    provider: &dyn StorageProvider,
    location: &ProviderObjectId,
) -> Result<Vec<ObjectInfo>, AppError> {
    let cancel = CancelFlag::new();
    let mut token = None;
    let mut objects = Vec::new();
    let mut pages = 0u32;
    loop {
        let request = PageRequest { page_size: PAGE_SIZE, page_token: token.clone() };
        let page = provider.list_page(location, &request, &cancel).await?;
        objects.extend(page.items);
        token = page.next_token;
        pages = pages.saturating_add(1);
        if token.is_none() {
            return Ok(objects);
        }
        if pages > 10_000 {
            return Err(AppError::Provider(unifs_provider_api::Error::internal()));
        }
    }
}

#[cfg(test)]
mod tests {
    use unifs_provider_api::{
        AccountInfo, ByteRange, Capabilities, Error as ProviderError, ListPage, LocationKind,
        ObjectName, ProviderChecksumAlg, ProviderFuture, UploadSession, UploadToken,
    };
    use unifs_types::ErrorKind;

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

        fn resume_upload(
            &self,
            _token: &UploadToken,
        ) -> ProviderFuture<'_, Box<dyn UploadSession>> {
            Self::unreachable_provider()
        }

        fn open_download(
            &self,
            _object_id: &ProviderObjectId,
            _range: Option<ByteRange>,
        ) -> ProviderFuture<'_, Box<dyn unifs_provider_api::DownloadBody>> {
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
            Box::pin(async {
                Ok(ListPage { items: Vec::new(), next_token: Some("more".to_owned()) })
            })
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
        let error =
            list_all(&EndlessPages, &location).await.expect_err("the cap must stop the loop");
        assert_eq!(error.code(), "provider.internal");
        assert_eq!(error.kind(), ErrorKind::Bug);
    }
}

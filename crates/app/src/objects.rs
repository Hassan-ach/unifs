use std::sync::Arc;

use crypto::{ContainerHeader, CONTAINER_HEADER_LEN};
use provider_api::{
    ByteRange, CancelFlag, MimeType, ObjectInfo, ObjectName, PageRequest, ProviderObjectId,
    StorageProvider,
};
use sync::{change_record_candidate, envelope_candidate, EnvelopeCandidate, RevisionCandidate};
use types::KeyVersion;
use vault::SnapshotObjectName;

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
        keep: types::EnvelopeRevision,
    ) -> Result<(), AppError> {
        for candidate in self.envelopes().await? {
            if candidate.name.revision() < keep {
                self.delete(&candidate.object).await?;
            }
        }
        Ok(())
    }

    pub(crate) async fn discard_uploaded(&self, provider_object_id: &[u8]) {
        match self.list_vault().await {
            Ok(objects) => {
                for object in
                    objects.iter().filter(|object| object.provider_object_id == provider_object_id)
                {
                    if let Err(error) = self.delete(object).await {
                        tracing::warn!(
                            code = error.code(),
                            "an uncommitted envelope could not be removed"
                        );
                    }
                }
            }
            Err(error) => {
                tracing::warn!(code = error.code(), "objects could not be listed to discard one");
            }
        }
    }

    pub(crate) async fn snapshots(
        &self,
    ) -> Result<Vec<(SnapshotObjectName, ObjectInfo)>, AppError> {
        Ok(snapshots_from(&self.list_vault().await?))
    }

    pub(crate) async fn change_records(&self) -> Result<Vec<RevisionCandidate>, AppError> {
        Ok(change_records_from(&self.list_vault().await?))
    }

    pub(crate) async fn sync_candidates(
        &self,
    ) -> Result<(Vec<RevisionCandidate>, Vec<(SnapshotObjectName, ObjectInfo)>), AppError> {
        let objects = self.list_vault().await?;
        Ok((change_records_from(&objects), snapshots_from(&objects)))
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
        let selected = sync::select_envelope(&listed).ok_or(AppError::EnvelopeConflict)?;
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
    Ok(sync::upload_object(provider, location, &object_name, bytes, &mime, &cancel).await?)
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
        if chunk.len() > max_bytes.saturating_sub(bytes.len()) {
            return Err(AppError::VaultTooLarge);
        }
        bytes.extend_from_slice(&chunk);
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
            return Err(AppError::Provider(provider_api::Error::internal()));
        }
    }
}

fn change_records_from(objects: &[ObjectInfo]) -> Vec<RevisionCandidate> {
    objects.iter().filter_map(|object| change_record_candidate(object).ok()).collect()
}

fn snapshots_from(objects: &[ObjectInfo]) -> Vec<(SnapshotObjectName, ObjectInfo)> {
    let mut snapshots: Vec<_> = objects
        .iter()
        .filter_map(|object| {
            let text = std::str::from_utf8(&object.name).ok()?;
            SnapshotObjectName::parse(text).ok().map(|name| (name, object.clone()))
        })
        .collect();
    snapshots.sort_by(|left, right| {
        right
            .0
            .revision()
            .cmp(&left.0.revision())
            .then_with(|| left.1.created_at.cmp(&right.1.created_at))
            .then_with(|| left.1.provider_object_id.cmp(&right.1.provider_object_id))
    });
    snapshots
}

#[cfg(test)]
mod tests;

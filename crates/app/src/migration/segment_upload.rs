use provider_api::{CancelFlag, MimeType, ObjectName, ProviderObjectId, StorageProvider};
use storage::{HasherFactory, MigrationSegment};
use types::{CloudObjectName, PartIndex, PartRecord, PartStatus};

use crate::error::AppError;

pub(super) struct SegmentUpload<'a> {
    pub(super) segment: &'a MigrationSegment,
    session: Box<dyn provider_api::UploadSession>,
    piece: u64,
    pub(super) buffer: Vec<u8>,
    pub(super) sent: u64,
    md5: storage::Md5Hasher,
    app: Box<dyn storage::StoredHasher>,
    cancel: &'a CancelFlag,
    cloud_name: CloudObjectName,
}

impl<'a> SegmentUpload<'a> {
    pub(super) async fn begin(
        destination: &dyn StorageProvider,
        segment: &'a MigrationSegment,
        name: ObjectName,
        cloud_name: CloudObjectName,
        piece_size: u32,
        cancel: &'a CancelFlag,
    ) -> Result<Self, AppError> {
        let location = destination.ensure_location(provider_api::LocationKind::Data).await?;
        let capabilities = destination.capabilities()?;
        let mime = MimeType::from_bytes(b"application/octet-stream").map_err(AppError::Provider)?;
        let session =
            destination.begin_upload(&location, &name, segment.byte_length, &mime).await?;
        let alignment = capabilities.piece_alignment.max(1);
        let piece = (u64::from(piece_size) / alignment).max(1) * alignment;
        Ok(Self {
            segment,
            session,
            piece,
            buffer: Vec::new(),
            sent: 0,
            md5: storage::Md5Hasher::new(),
            app: storage::Blake3HasherFactory.hasher(),
            cancel,
            cloud_name,
        })
    }

    pub(super) async fn push(&mut self, bytes: &[u8]) -> Result<(), AppError> {
        self.md5.update(bytes);
        self.app.update(bytes);
        self.buffer.extend_from_slice(bytes);
        while u64::try_from(self.buffer.len()).unwrap_or(u64::MAX) >= self.piece {
            let length = usize::try_from(self.piece)
                .map_err(|_| AppError::Storage(storage::Error::InvalidLayout))?;
            self.send(length).await?;
        }
        Ok(())
    }

    pub(super) async fn send(&mut self, length: usize) -> Result<(), AppError> {
        if self.cancel.is_cancelled() {
            return Err(AppError::OperationCancelled);
        }
        let piece =
            self.buffer.get(..length).ok_or(AppError::Storage(storage::Error::InvalidLayout))?;
        let confirmed = self.session.send_piece(self.sent, piece, self.cancel).await?;
        let expected = self
            .sent
            .checked_add(u64::try_from(length).unwrap_or(u64::MAX))
            .ok_or(AppError::Storage(storage::Error::InvalidLayout))?;
        if confirmed != expected {
            return Err(AppError::Storage(storage::Error::OffsetMismatch {
                expected,
                actual: confirmed,
            }));
        }
        self.sent = confirmed;
        self.buffer.drain(..length);
        Ok(())
    }

    pub(super) async fn finish(mut self) -> Result<PartRecord, AppError> {
        let pending = self.buffer.len();
        if pending > 0 {
            self.send(pending).await?;
        }
        if self.sent != self.segment.byte_length {
            return Err(AppError::Storage(storage::Error::DownloadShort {
                expected: self.segment.byte_length,
                actual: self.sent,
            }));
        }
        let info = self.session.finish().await?;
        if info.size != self.segment.byte_length {
            return Err(AppError::Storage(storage::Error::ProviderSizeMismatch {
                expected: self.segment.byte_length,
                actual: info.size,
            }));
        }
        let expected_md5 = self.md5.finish();
        if let Some(checksum) = &info.checksum {
            if checksum != &expected_md5 {
                return Err(AppError::Storage(storage::Error::ChecksumMismatch));
            }
        }
        let provider_object_id =
            ProviderObjectId::parse_bytes(&info.provider_object_id).map_err(AppError::Types)?;
        let app_hash = self.app.finish();
        Ok(PartRecord {
            file_id: self.segment.file_id,
            part_index: PartIndex(0),
            byte_offset: self.segment.byte_offset,
            byte_length: self.segment.byte_length,
            account_id: self.segment.account_id,
            provider_object_id,
            cloud_object_name: self.cloud_name,
            provider_hash: info.checksum,
            app_hash: Some(app_hash),
            provider_modified_at: info.modified_at,
            status: PartStatus::Verified,
        })
    }
}

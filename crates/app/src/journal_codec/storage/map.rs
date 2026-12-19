use ::storage::{
    DeleteState, DownloadState, OperationId, RelocationKind, RelocationState, UploadState,
};

use crate::error::AppError;

pub(super) fn operation_bytes(operation: &OperationId) -> Vec<u8> {
    operation.as_bytes().to_vec()
}

pub(super) fn operation_id(bytes: &[u8]) -> Result<OperationId, AppError> {
    let fixed: [u8; 16] =
        bytes.try_into().map_err(|_| AppError::Storage(storage::Error::JournalStore))?;
    Ok(OperationId::from_bytes(fixed))
}

pub(super) fn upload_state(value: UploadState) -> u8 {
    match value {
        UploadState::Planned => 0,
        UploadState::Reserved => 1,
        UploadState::Uploading => 2,
        UploadState::PartsVerified => 3,
        UploadState::VaultCommitInFlight => 7,
        UploadState::VaultCommitted => 4,
        UploadState::Complete => 5,
        UploadState::RolledBack => 6,
    }
}

pub(super) fn upload_state_from(value: u8) -> Result<UploadState, AppError> {
    match value {
        0 => Ok(UploadState::Planned),
        1 => Ok(UploadState::Reserved),
        2 => Ok(UploadState::Uploading),
        3 => Ok(UploadState::PartsVerified),
        4 => Ok(UploadState::VaultCommitted),
        5 => Ok(UploadState::Complete),
        6 => Ok(UploadState::RolledBack),
        7 => Ok(UploadState::VaultCommitInFlight),
        _ => Err(AppError::Storage(storage::Error::JournalStore)),
    }
}

pub(super) fn download_state(value: DownloadState) -> u8 {
    match value {
        DownloadState::Planned => 0,
        DownloadState::PartsChecked => 1,
        DownloadState::Streaming => 2,
        DownloadState::Verified => 3,
        DownloadState::Done => 4,
        DownloadState::Flagged => 5,
    }
}

pub(super) fn download_state_from(value: u8) -> Result<DownloadState, AppError> {
    match value {
        0 => Ok(DownloadState::Planned),
        1 => Ok(DownloadState::PartsChecked),
        2 => Ok(DownloadState::Streaming),
        3 => Ok(DownloadState::Verified),
        4 => Ok(DownloadState::Done),
        5 => Ok(DownloadState::Flagged),
        _ => Err(AppError::Storage(storage::Error::JournalStore)),
    }
}

pub(super) fn delete_state(value: DeleteState) -> u8 {
    match value {
        DeleteState::Planned => 0,
        DeleteState::MarkedDeleting => 1,
        DeleteState::PartsDeleted => 2,
        DeleteState::NodeRemoved => 3,
        DeleteState::Done => 4,
    }
}

pub(super) fn delete_state_from(value: u8) -> Result<DeleteState, AppError> {
    match value {
        0 => Ok(DeleteState::Planned),
        1 => Ok(DeleteState::MarkedDeleting),
        2 => Ok(DeleteState::PartsDeleted),
        3 => Ok(DeleteState::NodeRemoved),
        4 => Ok(DeleteState::Done),
        _ => Err(AppError::Storage(storage::Error::JournalStore)),
    }
}

pub(super) fn relocation_kind(value: RelocationKind) -> u8 {
    match value {
        RelocationKind::Migration => 0,
        RelocationKind::Consolidation => 1,
    }
}

pub(super) fn relocation_kind_from(value: u8) -> Result<RelocationKind, AppError> {
    match value {
        0 => Ok(RelocationKind::Migration),
        1 => Ok(RelocationKind::Consolidation),
        _ => Err(AppError::Storage(storage::Error::JournalStore)),
    }
}

pub(super) fn relocation_state(value: RelocationState) -> u8 {
    match value {
        RelocationState::Planned => 0,
        RelocationState::Reserved => 1,
        RelocationState::Copied => 2,
        RelocationState::Verified => 3,
        RelocationState::Committed => 4,
        RelocationState::OldDeleted => 5,
        RelocationState::Done => 6,
        RelocationState::RolledBack => 7,
    }
}

pub(super) fn relocation_state_from(value: u8) -> Result<RelocationState, AppError> {
    match value {
        0 => Ok(RelocationState::Planned),
        1 => Ok(RelocationState::Reserved),
        2 => Ok(RelocationState::Copied),
        3 => Ok(RelocationState::Verified),
        4 => Ok(RelocationState::Committed),
        5 => Ok(RelocationState::OldDeleted),
        6 => Ok(RelocationState::Done),
        7 => Ok(RelocationState::RolledBack),
        _ => Err(AppError::Storage(storage::Error::JournalStore)),
    }
}

pub(super) fn flag(value: storage::FlagReason) -> u8 {
    match value {
        storage::FlagReason::MetadataMismatch => 0,
        storage::FlagReason::ProviderSizeMismatch => 1,
        storage::FlagReason::ChecksumMismatch => 2,
        storage::FlagReason::AppHashMismatch => 3,
        storage::FlagReason::DownloadShort => 4,
        storage::FlagReason::DecodeFailed => 5,
        storage::FlagReason::ObjectMissing => 6,
    }
}

pub(super) fn flag_from(value: u8) -> Result<storage::FlagReason, AppError> {
    match value {
        0 => Ok(storage::FlagReason::MetadataMismatch),
        1 => Ok(storage::FlagReason::ProviderSizeMismatch),
        2 => Ok(storage::FlagReason::ChecksumMismatch),
        3 => Ok(storage::FlagReason::AppHashMismatch),
        4 => Ok(storage::FlagReason::DownloadShort),
        5 => Ok(storage::FlagReason::DecodeFailed),
        6 => Ok(storage::FlagReason::ObjectMissing),
        _ => Err(AppError::Storage(storage::Error::JournalStore)),
    }
}

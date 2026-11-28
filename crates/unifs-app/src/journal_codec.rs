use serde::{Deserialize, Serialize};
use unifs_storage::{
    DeleteJournal, DeletePartLocation, DeleteState, DownloadJournal, DownloadState, JournalRecord,
    OperationId, RelocationJournal, RelocationKind, RelocationState, UploadJournal,
    UploadPartJournal, UploadState,
};
use unifs_types::{
    AccountId, AppHash, CloudObjectName, FileId, PartIndex, PartStatus, ProviderHash,
    ProviderObjectId, ProviderTimestamp, Timestamp,
};

use crate::error::AppError;

#[derive(Serialize, Deserialize)]
enum WireJournal {
    Upload(WireUpload),
    Download(WireDownload),
    Delete(WireDelete),
    Relocation(WireRelocation),
}

#[derive(Serialize, Deserialize)]
struct WireUpload {
    operation_id: Vec<u8>,
    file_id: FileId,
    state: u8,
    stored_size: u64,
    #[serde(default)]
    vault_commit_record: Option<String>,
    parts: Vec<WireUploadPart>,
    created_at: Timestamp,
    updated_at: Timestamp,
}

#[derive(Serialize, Deserialize)]
struct WireUploadPart {
    plan: WirePartPlan,
    cloud_object_name: Option<CloudObjectName>,
    token: Option<Vec<u8>>,
    confirmed_offset: u64,
    provider_object_id: Option<ProviderObjectId>,
    provider_hash: Option<ProviderHash>,
    app_hash: Option<AppHash>,
    provider_modified_at: Option<ProviderTimestamp>,
    status: PartStatus,
}

#[derive(Serialize, Deserialize)]
struct WirePartPlan {
    part_index: PartIndex,
    byte_offset: u64,
    byte_length: u64,
    account_id: AccountId,
}

#[derive(Serialize, Deserialize)]
struct WireDownload {
    operation_id: Vec<u8>,
    file_id: FileId,
    state: u8,
    total_parts: u32,
    checked_parts: u32,
    flagged: Option<u8>,
    created_at: Timestamp,
    updated_at: Timestamp,
}

#[derive(Serialize, Deserialize)]
struct WireDelete {
    operation_id: Vec<u8>,
    file_id: FileId,
    state: u8,
    parts: Vec<WireDeletePart>,
    created_at: Timestamp,
    updated_at: Timestamp,
}

#[derive(Serialize, Deserialize)]
struct WireDeletePart {
    account_id: AccountId,
    provider_object_id: ProviderObjectId,
}

#[derive(Serialize, Deserialize)]
struct WireRelocation {
    operation_id: Vec<u8>,
    kind: u8,
    state: u8,
    segments: Vec<WireSegment>,
    created_at: Timestamp,
    updated_at: Timestamp,
}

#[derive(Serialize, Deserialize)]
struct WireSegment {
    file_id: FileId,
    source_part_index: PartIndex,
    source_byte_offset: u64,
    account_id: AccountId,
    byte_offset: u64,
    byte_length: u64,
}

fn operation_bytes(operation: &OperationId) -> Vec<u8> {
    operation.as_bytes().to_vec()
}

fn operation_id(bytes: &[u8]) -> Result<OperationId, AppError> {
    let fixed: [u8; 16] =
        bytes.try_into().map_err(|_| AppError::Storage(unifs_storage::Error::JournalStore))?;
    Ok(OperationId::from_bytes(fixed))
}

fn upload_state(value: UploadState) -> u8 {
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

fn upload_state_from(value: u8) -> Result<UploadState, AppError> {
    match value {
        0 => Ok(UploadState::Planned),
        1 => Ok(UploadState::Reserved),
        2 => Ok(UploadState::Uploading),
        3 => Ok(UploadState::PartsVerified),
        4 => Ok(UploadState::VaultCommitted),
        5 => Ok(UploadState::Complete),
        6 => Ok(UploadState::RolledBack),
        7 => Ok(UploadState::VaultCommitInFlight),
        _ => Err(AppError::Storage(unifs_storage::Error::JournalStore)),
    }
}

fn download_state(value: DownloadState) -> u8 {
    match value {
        DownloadState::Planned => 0,
        DownloadState::PartsChecked => 1,
        DownloadState::Streaming => 2,
        DownloadState::Verified => 3,
        DownloadState::Done => 4,
        DownloadState::Flagged => 5,
    }
}

fn download_state_from(value: u8) -> Result<DownloadState, AppError> {
    match value {
        0 => Ok(DownloadState::Planned),
        1 => Ok(DownloadState::PartsChecked),
        2 => Ok(DownloadState::Streaming),
        3 => Ok(DownloadState::Verified),
        4 => Ok(DownloadState::Done),
        5 => Ok(DownloadState::Flagged),
        _ => Err(AppError::Storage(unifs_storage::Error::JournalStore)),
    }
}

fn delete_state(value: DeleteState) -> u8 {
    match value {
        DeleteState::Planned => 0,
        DeleteState::MarkedDeleting => 1,
        DeleteState::PartsDeleted => 2,
        DeleteState::NodeRemoved => 3,
        DeleteState::Done => 4,
    }
}

fn delete_state_from(value: u8) -> Result<DeleteState, AppError> {
    match value {
        0 => Ok(DeleteState::Planned),
        1 => Ok(DeleteState::MarkedDeleting),
        2 => Ok(DeleteState::PartsDeleted),
        3 => Ok(DeleteState::NodeRemoved),
        4 => Ok(DeleteState::Done),
        _ => Err(AppError::Storage(unifs_storage::Error::JournalStore)),
    }
}

fn relocation_kind(value: RelocationKind) -> u8 {
    match value {
        RelocationKind::Migration => 0,
        RelocationKind::Consolidation => 1,
    }
}

fn relocation_kind_from(value: u8) -> Result<RelocationKind, AppError> {
    match value {
        0 => Ok(RelocationKind::Migration),
        1 => Ok(RelocationKind::Consolidation),
        _ => Err(AppError::Storage(unifs_storage::Error::JournalStore)),
    }
}

fn relocation_state(value: RelocationState) -> u8 {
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

fn relocation_state_from(value: u8) -> Result<RelocationState, AppError> {
    match value {
        0 => Ok(RelocationState::Planned),
        1 => Ok(RelocationState::Reserved),
        2 => Ok(RelocationState::Copied),
        3 => Ok(RelocationState::Verified),
        4 => Ok(RelocationState::Committed),
        5 => Ok(RelocationState::OldDeleted),
        6 => Ok(RelocationState::Done),
        7 => Ok(RelocationState::RolledBack),
        _ => Err(AppError::Storage(unifs_storage::Error::JournalStore)),
    }
}

fn flag(value: unifs_storage::FlagReason) -> u8 {
    match value {
        unifs_storage::FlagReason::MetadataMismatch => 0,
        unifs_storage::FlagReason::ProviderSizeMismatch => 1,
        unifs_storage::FlagReason::ChecksumMismatch => 2,
        unifs_storage::FlagReason::AppHashMismatch => 3,
        unifs_storage::FlagReason::DownloadShort => 4,
        unifs_storage::FlagReason::DecodeFailed => 5,
    }
}

fn flag_from(value: u8) -> Result<unifs_storage::FlagReason, AppError> {
    match value {
        0 => Ok(unifs_storage::FlagReason::MetadataMismatch),
        1 => Ok(unifs_storage::FlagReason::ProviderSizeMismatch),
        2 => Ok(unifs_storage::FlagReason::ChecksumMismatch),
        3 => Ok(unifs_storage::FlagReason::AppHashMismatch),
        4 => Ok(unifs_storage::FlagReason::DownloadShort),
        5 => Ok(unifs_storage::FlagReason::DecodeFailed),
        _ => Err(AppError::Storage(unifs_storage::Error::JournalStore)),
    }
}

pub(crate) fn encode(record: &JournalRecord) -> Result<Vec<u8>, AppError> {
    let wire = match record {
        JournalRecord::Upload(journal) => WireJournal::Upload(WireUpload {
            operation_id: operation_bytes(&journal.operation_id),
            file_id: journal.file_id,
            state: upload_state(journal.state),
            stored_size: journal.stored_size,
            vault_commit_record: journal.vault_commit_record.clone(),
            parts: journal
                .parts
                .iter()
                .map(|part| WireUploadPart {
                    plan: WirePartPlan {
                        part_index: part.plan.part_index,
                        byte_offset: part.plan.byte_offset,
                        byte_length: part.plan.byte_length,
                        account_id: part.plan.account_id,
                    },
                    cloud_object_name: part.cloud_object_name,
                    token: part.token.as_ref().map(|token| token.bytes().to_vec()),
                    confirmed_offset: part.confirmed_offset,
                    provider_object_id: part.provider_object_id.clone(),
                    provider_hash: part.provider_hash.clone(),
                    app_hash: part.app_hash.clone(),
                    provider_modified_at: part.provider_modified_at.clone(),
                    status: part.status,
                })
                .collect(),
            created_at: journal.created_at,
            updated_at: journal.updated_at,
        }),
        JournalRecord::Download(journal) => WireJournal::Download(WireDownload {
            operation_id: operation_bytes(&journal.operation_id),
            file_id: journal.file_id,
            state: download_state(journal.state),
            total_parts: journal.total_parts,
            checked_parts: journal.checked_parts,
            flagged: journal.flagged.map(flag),
            created_at: journal.created_at,
            updated_at: journal.updated_at,
        }),
        JournalRecord::Delete(journal) => WireJournal::Delete(WireDelete {
            operation_id: operation_bytes(&journal.operation_id),
            file_id: journal.file_id,
            state: delete_state(journal.state),
            parts: journal
                .parts
                .iter()
                .map(|part| WireDeletePart {
                    account_id: part.account_id,
                    provider_object_id: part.provider_object_id.clone(),
                })
                .collect(),
            created_at: journal.created_at,
            updated_at: journal.updated_at,
        }),
        JournalRecord::Relocation(journal) => WireJournal::Relocation(WireRelocation {
            operation_id: operation_bytes(&journal.operation_id),
            kind: relocation_kind(journal.kind),
            state: relocation_state(journal.state),
            segments: journal
                .segments
                .iter()
                .map(|segment| WireSegment {
                    file_id: segment.file_id,
                    source_part_index: segment.source_part_index,
                    source_byte_offset: segment.source_byte_offset,
                    account_id: segment.account_id,
                    byte_offset: segment.byte_offset,
                    byte_length: segment.byte_length,
                })
                .collect(),
            created_at: journal.created_at,
            updated_at: journal.updated_at,
        }),
    };
    let mut bytes = Vec::new();
    ciborium::ser::into_writer(&wire, &mut bytes)
        .map_err(|_| AppError::Storage(unifs_storage::Error::JournalStore))?;
    Ok(bytes)
}

pub(crate) fn decode(bytes: &[u8]) -> Result<JournalRecord, AppError> {
    let mut cursor = bytes;
    let wire: WireJournal = ciborium::de::from_reader(&mut cursor)
        .map_err(|_| AppError::Storage(unifs_storage::Error::JournalStore))?;
    if !cursor.is_empty() {
        return Err(AppError::Storage(unifs_storage::Error::JournalStore));
    }
    match wire {
        WireJournal::Upload(wire) => {
            let mut parts = Vec::with_capacity(wire.parts.len());
            for part in wire.parts {
                let token = match part.token {
                    Some(token) => Some(
                        unifs_provider_api::UploadToken::from_bytes(&token)
                            .map_err(AppError::Provider)?,
                    ),
                    None => None,
                };
                parts.push(UploadPartJournal {
                    plan: unifs_storage::PartPlan {
                        part_index: part.plan.part_index,
                        byte_offset: part.plan.byte_offset,
                        byte_length: part.plan.byte_length,
                        account_id: part.plan.account_id,
                    },
                    cloud_object_name: part.cloud_object_name,
                    token,
                    confirmed_offset: part.confirmed_offset,
                    provider_object_id: part.provider_object_id,
                    provider_hash: part.provider_hash,
                    app_hash: part.app_hash,
                    provider_modified_at: part.provider_modified_at,
                    status: part.status,
                });
            }
            Ok(JournalRecord::Upload(UploadJournal {
                operation_id: operation_id(&wire.operation_id)?,
                file_id: wire.file_id,
                state: upload_state_from(wire.state)?,
                stored_size: wire.stored_size,
                vault_commit_record: wire.vault_commit_record,
                parts,
                created_at: wire.created_at,
                updated_at: wire.updated_at,
            }))
        }
        WireJournal::Download(wire) => Ok(JournalRecord::Download(DownloadJournal {
            operation_id: operation_id(&wire.operation_id)?,
            file_id: wire.file_id,
            state: download_state_from(wire.state)?,
            total_parts: wire.total_parts,
            checked_parts: wire.checked_parts,
            flagged: match wire.flagged {
                Some(value) => Some(flag_from(value)?),
                None => None,
            },
            created_at: wire.created_at,
            updated_at: wire.updated_at,
        })),
        WireJournal::Delete(wire) => Ok(JournalRecord::Delete(DeleteJournal {
            operation_id: operation_id(&wire.operation_id)?,
            file_id: wire.file_id,
            state: delete_state_from(wire.state)?,
            parts: wire
                .parts
                .into_iter()
                .map(|part| DeletePartLocation {
                    account_id: part.account_id,
                    provider_object_id: part.provider_object_id,
                })
                .collect(),
            created_at: wire.created_at,
            updated_at: wire.updated_at,
        })),
        WireJournal::Relocation(wire) => Ok(JournalRecord::Relocation(RelocationJournal {
            operation_id: operation_id(&wire.operation_id)?,
            kind: relocation_kind_from(wire.kind)?,
            state: relocation_state_from(wire.state)?,
            segments: wire
                .segments
                .into_iter()
                .map(|segment| unifs_storage::MigrationSegment {
                    file_id: segment.file_id,
                    source_part_index: segment.source_part_index,
                    source_byte_offset: segment.source_byte_offset,
                    account_id: segment.account_id,
                    byte_offset: segment.byte_offset,
                    byte_length: segment.byte_length,
                })
                .collect(),
            created_at: wire.created_at,
            updated_at: wire.updated_at,
        })),
    }
}

pub(crate) fn journal_is_terminal(record: &JournalRecord) -> bool {
    match record {
        JournalRecord::Upload(journal) => {
            matches!(journal.state, UploadState::Complete | UploadState::RolledBack)
        }
        JournalRecord::Download(journal) => {
            matches!(journal.state, DownloadState::Done | DownloadState::Flagged)
        }
        JournalRecord::Delete(journal) => journal.state == DeleteState::Done,
        JournalRecord::Relocation(journal) => {
            matches!(journal.state, RelocationState::Done | RelocationState::RolledBack)
        }
    }
}

#[derive(Serialize, Deserialize)]
struct WireKeyJournal {
    state: String,
    lookup_ids: Vec<String>,
    #[serde(default)]
    previous_lookup_ids: Vec<String>,
}

pub(crate) fn encode_key_journal(state: &str, lookup_ids: &[String]) -> Result<Vec<u8>, AppError> {
    encode_key_journal_with_previous(state, lookup_ids, &[])
}

pub(crate) fn encode_key_journal_with_previous(
    state: &str,
    lookup_ids: &[String],
    previous_lookup_ids: &[String],
) -> Result<Vec<u8>, AppError> {
    let mut bytes = Vec::new();
    ciborium::ser::into_writer(
        &WireKeyJournal {
            state: state.to_owned(),
            lookup_ids: lookup_ids.to_vec(),
            previous_lookup_ids: previous_lookup_ids.to_vec(),
        },
        &mut bytes,
    )
    .map_err(|_| AppError::Storage(unifs_storage::Error::JournalStore))?;
    Ok(bytes)
}

pub(crate) fn decode_key_journal_full(
    bytes: &[u8],
) -> Result<(String, Vec<String>, Vec<String>), AppError> {
    let mut cursor = bytes;
    let wire: WireKeyJournal = ciborium::de::from_reader(&mut cursor)
        .map_err(|_| AppError::Storage(unifs_storage::Error::JournalStore))?;
    if !cursor.is_empty() {
        return Err(AppError::Storage(unifs_storage::Error::JournalStore));
    }
    Ok((wire.state, wire.lookup_ids, wire.previous_lookup_ids))
}

#[cfg(test)]
mod tests {
    use super::*;
    use unifs_storage::{
        DeleteJournal, DownloadJournal, MigrationSegment, RelocationJournal, RelocationKind,
    };
    use unifs_types::{AccountId, DeviceId};

    fn operation() -> OperationId {
        OperationId::from_bytes([3u8; 16])
    }

    fn file() -> FileId {
        FileId::from_uuid(uuid::Uuid::from_u128(4))
    }

    fn now() -> Timestamp {
        Timestamp { unix_ms: 1_700_000_000_000 }
    }

    #[test]
    fn all_journal_variants_round_trip() {
        let download =
            JournalRecord::Download(DownloadJournal::start(operation(), file(), 2, now()));
        assert_eq!(decode(&encode(&download).unwrap()).unwrap(), download);
        let delete =
            JournalRecord::Delete(DeleteJournal::start(operation(), file(), Vec::new(), now()));
        assert_eq!(decode(&encode(&delete).unwrap()).unwrap(), delete);
        let segment = MigrationSegment {
            file_id: file(),
            source_part_index: PartIndex(0),
            source_byte_offset: 0,
            account_id: AccountId::from_uuid(uuid::Uuid::from_u128(8)),
            byte_offset: 0,
            byte_length: 16,
        };
        let relocation = JournalRecord::Relocation(RelocationJournal::start(
            operation(),
            RelocationKind::Migration,
            vec![segment],
            now(),
        ));
        assert_eq!(decode(&encode(&relocation).unwrap()).unwrap(), relocation);
        let _ = DeviceId::from_uuid(uuid::Uuid::from_u128(9));
    }

    #[test]
    fn key_journal_payloads_round_trip_and_terminal_states_are_known() {
        let payload = encode_key_journal_with_previous(
            "new_copies_uploaded",
            &["aa".to_owned()],
            &["bb".to_owned()],
        )
        .unwrap();
        let (state, lookups, previous) = decode_key_journal_full(&payload).unwrap();
        assert_eq!(state, "new_copies_uploaded");
        assert_eq!(lookups, vec!["aa".to_owned()]);
        assert_eq!(previous, vec!["bb".to_owned()]);
        let download =
            JournalRecord::Download(DownloadJournal::start(operation(), file(), 0, now()));
        assert!(!journal_is_terminal(&download));
        let done = JournalRecord::Delete(DeleteJournal {
            operation_id: operation(),
            file_id: file(),
            state: DeleteState::Done,
            parts: Vec::new(),
            created_at: now(),
            updated_at: now(),
        });
        assert!(journal_is_terminal(&done));
    }
}

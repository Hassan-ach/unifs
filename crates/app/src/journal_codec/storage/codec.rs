use crate::error::AppError;
use ::storage::{
    DeleteJournal, DeletePartLocation, DeleteState, DownloadJournal, DownloadState, JournalRecord,
    RelocationJournal, RelocationState, UploadJournal, UploadPartJournal, UploadState,
};

use super::map::*;
use super::wire::*;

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
        .map_err(|_| AppError::Storage(storage::Error::JournalStore))?;
    Ok(bytes)
}

pub(crate) fn decode(bytes: &[u8]) -> Result<JournalRecord, AppError> {
    let mut cursor = bytes;
    let wire: WireJournal = ciborium::de::from_reader(&mut cursor)
        .map_err(|_| AppError::Storage(storage::Error::JournalStore))?;
    if !cursor.is_empty() {
        return Err(AppError::Storage(storage::Error::JournalStore));
    }
    match wire {
        WireJournal::Upload(wire) => {
            let mut parts = Vec::with_capacity(wire.parts.len());
            for part in wire.parts {
                let token = match part.token {
                    Some(token) => Some(
                        provider_api::UploadToken::from_bytes(&token)
                            .map_err(AppError::Provider)?,
                    ),
                    None => None,
                };
                parts.push(UploadPartJournal {
                    plan: storage::PartPlan {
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
                .map(|segment| storage::MigrationSegment {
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

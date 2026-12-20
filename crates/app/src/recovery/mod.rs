use std::sync::Arc;

use storage::OperationId;

use crate::error::AppError;
use crate::journal_codec;
use crate::state::CoreState;
use crate::storage_adapters::DbStoragePorts;

mod delete;
mod relocation;
mod upload;

use delete::resume_delete;
pub(crate) use delete::{finish as finish_delete, pending as pending_deletes, run as run_delete};
use relocation::recover_relocation;
pub(crate) use relocation::relocation_committed;
use upload::{roll_forward_upload, rollback_upload, sweep_rolled_back_upload};

pub(crate) use upload::{
    load_upload_journal, resolve_commit_record, resolve_upload_commit, UploadCommitOutcome,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RecoveryReport {
    pub reservations_released: u64,
    pub uploads_rolled_back: u64,
    pub deletes_resumed: u64,
    pub relocations_recovered: u64,
    pub errors: u64,
}

fn operation_from_request(request: types::RequestId) -> OperationId {
    OperationId::from_bytes(request.wire_bytes())
}

pub(crate) async fn recover_interrupted(state: &mut CoreState) -> Result<RecoveryReport, AppError> {
    match state.session_state() {
        Ok(_) => {}
        Err(AppError::VaultLocked) => return Ok(RecoveryReport::default()),
        Err(error) => return Err(error),
    }
    let mut report = RecoveryReport {
        reservations_released: state.db.release_orphaned_reservations()?,
        ..RecoveryReport::default()
    };
    let entries = state.db.journal_entries(None)?;
    for entry in entries {
        if let Err(error) = recover_entry(state, &entry, &mut report).await {
            tracing::warn!(
                request_id = ?entry.operation_id,
                code = %error.code(),
                "journal entry could not be recovered"
            );
            report.errors = report.errors.saturating_add(1);
        }
    }
    Ok(report)
}

async fn recover_entry(
    state: &mut CoreState,
    entry: &db::JournalEntry,
    report: &mut RecoveryReport,
) -> Result<(), AppError> {
    if entry.state == db::JournalState::Applied && entry.kind == db::JournalKind::Upload {
        let storage::JournalRecord::Upload(journal) = journal_codec::decode(&entry.payload)? else {
            return Err(AppError::Storage(storage::Error::JournalStore));
        };
        if matches!(
            journal.state,
            storage::UploadState::VaultCommitted | storage::UploadState::Complete
        ) {
            roll_forward_upload(state, &journal).await?;
        } else if journal.state == storage::UploadState::RolledBack {
            sweep_rolled_back_upload(state, &journal).await?;
        }
        return Ok(());
    }
    if entry.state == db::JournalState::Pending
        && matches!(
            entry.kind,
            db::JournalKind::MasterAccountMove | db::JournalKind::RecoverySetReplacement
        )
    {
        match entry.kind {
            db::JournalKind::MasterAccountMove => tracing::warn!(
                request_id = ?entry.operation_id,
                "abandoning an interrupted master-account move"
            ),
            _ => tracing::warn!(
                request_id = ?entry.operation_id,
                "abandoning an unfinished recovery-set replacement; the previous recovery copies stay valid"
            ),
        }
        state.db.release_transaction(entry.operation_id)?;
        state.db.mark_journal_failed(entry.operation_id, entry.updated_at)?;
        return Ok(());
    }
    if entry.state != db::JournalState::Pending {
        return Ok(());
    }
    if !matches!(
        entry.kind,
        db::JournalKind::Upload | db::JournalKind::Delete | db::JournalKind::Migration
    ) {
        return Ok(());
    }
    let record = match journal_codec::decode(&entry.payload) {
        Ok(record) => record,
        Err(error) => {
            tracing::warn!(code = %error.code(), "journal entry could not be decoded");
            state.db.release_transaction(entry.operation_id)?;
            state.db.mark_journal_failed(entry.operation_id, entry.updated_at)?;
            return Ok(());
        }
    };
    match &record {
        storage::JournalRecord::Upload(journal)
            if journal.state == storage::UploadState::VaultCommitInFlight =>
        {
            match resolve_upload_commit(state, operation_from_request(entry.operation_id)).await? {
                UploadCommitOutcome::Committed => {
                    let mut finished = journal.clone();
                    let at = state.clock.now()?;
                    {
                        let storage =
                            DbStoragePorts::new(state.db.clone(), Arc::clone(&state.clock));
                        storage::finish_upload(&mut finished, &storage, &storage, at)?;
                    }
                }
                UploadCommitOutcome::Absent => {
                    rollback_upload(state, operation_from_request(entry.operation_id), &record)
                        .await?;
                    report.uploads_rolled_back = report.uploads_rolled_back.saturating_add(1);
                }
            }
        }
        storage::JournalRecord::Upload(journal)
            if matches!(
                journal.state,
                storage::UploadState::VaultCommitted | storage::UploadState::Complete
            ) =>
        {
            roll_forward_upload(state, journal).await?;
        }
        storage::JournalRecord::Upload(journal)
            if !matches!(
                journal.state,
                storage::UploadState::VaultCommitted | storage::UploadState::Complete
            ) =>
        {
            rollback_upload(state, operation_from_request(entry.operation_id), &record).await?;
            report.uploads_rolled_back = report.uploads_rolled_back.saturating_add(1);
        }
        storage::JournalRecord::Delete(_) => {
            resume_delete(state, operation_from_request(entry.operation_id)).await?;
            report.deletes_resumed = report.deletes_resumed.saturating_add(1);
        }
        storage::JournalRecord::Relocation(_journal) => {
            recover_relocation(state, operation_from_request(entry.operation_id), &record).await?;
            report.relocations_recovered = report.relocations_recovered.saturating_add(1);
        }
        _ => {}
    }
    Ok(())
}

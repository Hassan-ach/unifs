use super::*;

use types::Timestamp;

use crate::error::Error;
use crate::event::FlagReason;
use crate::journal::{JournalStore, UploadEvent, UploadJournal, UploadPartJournal, UploadState};
use crate::reservation::{release_plan, ReservationStore};

pub fn flag_reason_for_error(error: &Error) -> FlagReason {
    match error {
        Error::ProviderSizeMismatch { .. } => FlagReason::ProviderSizeMismatch,
        Error::ChecksumMismatch => FlagReason::ChecksumMismatch,
        Error::MetadataMismatch => FlagReason::MetadataMismatch,
        Error::AppHashMismatch => FlagReason::AppHashMismatch,
        Error::DownloadShort { .. } => FlagReason::DownloadShort,
        Error::Crypto(_) => FlagReason::DecodeFailed,
        _ => FlagReason::DecodeFailed,
    }
}

pub fn begin_vault_commit(
    journal: &mut UploadJournal,
    record: String,
    store: &dyn JournalStore,
    now: Timestamp,
) -> Result<(), Error> {
    if journal.state == UploadState::PartsVerified {
        journal.apply(UploadEvent::VaultCommitStarted { record }, now)?;
        save(store, journal)?;
    }
    Ok(())
}

pub fn finish_upload(
    journal: &mut UploadJournal,
    store: &dyn JournalStore,
    reservations: &dyn ReservationStore,
    now: Timestamp,
) -> Result<(), Error> {
    if journal.state == UploadState::VaultCommitInFlight {
        journal.apply(UploadEvent::VaultCommitted, now)?;
        save(store, journal)?;
    }
    match journal.state {
        UploadState::VaultCommitted => {
            release_plan(reservations, &journal.operation_id)?;
            journal.apply(UploadEvent::Finish, now)?;
            save(store, journal)
        }
        UploadState::Complete => save(store, journal),
        _ => Ok(()),
    }
}

pub fn abort_upload(
    journal: &mut UploadJournal,
    store: &dyn JournalStore,
    reservations: &dyn ReservationStore,
    now: Timestamp,
) -> Result<(), Error> {
    if matches!(
        journal.state,
        UploadState::Planned
            | UploadState::Reserved
            | UploadState::Uploading
            | UploadState::PartsVerified
            | UploadState::VaultCommitInFlight
    ) {
        journal.apply(UploadEvent::Rollback, now)?;
        save(store, journal)?;
        release_plan(reservations, &journal.operation_id)?;
    }
    Ok(())
}

pub fn remaining_upload_parts(journal: &UploadJournal) -> Vec<&UploadPartJournal> {
    journal.parts.iter().filter(|part| part.provider_object_id.is_none()).collect()
}

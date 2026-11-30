use std::sync::{Arc, Mutex};

use provider_api::StorageProvider;
use storage::{
    AccountCapacity, AccountSpace, CommitSink, CommittedPart, PartRecord, RetryControl,
    StorageChange,
};
use types::{AccountId, AccountStatus, FileId, PartIndex};

use crate::error::AppError;
use crate::state::CoreState;

#[cfg(test)]
use crate::journal_codec;
#[cfg(test)]
use db::{Database, JournalKind};
#[cfg(test)]
use storage::{JournalRecord, JournalStore, Reservation, ReservationStore};
#[cfg(test)]
use support::Clock;

mod db_ports;

#[cfg(test)]
mod in_memory;

#[cfg(test)]
use in_memory::{MemoryJournalStore, MemoryReservations};

pub(crate) use db_ports::DbStoragePorts;

#[derive(Default)]
pub(crate) struct CapturedCommit {
    inner: Mutex<Option<StorageChange>>,
}

impl CapturedCommit {
    #[cfg(test)]
    pub(crate) fn take(&self) -> Option<StorageChange> {
        self.inner.lock().ok().and_then(|mut inner| inner.take())
    }
}

impl CommitSink for CapturedCommit {
    fn commit(&self, change: &StorageChange) -> Result<(), storage::Error> {
        if let Ok(mut inner) = self.inner.lock() {
            *inner = Some(change.clone());
        }
        Ok(())
    }
}

pub(crate) struct CancelRetry {
    pub cancel: provider_api::CancelFlag,
}

impl RetryControl for CancelRetry {
    fn before_retry(&self, _delay_ms: u64) -> Result<(), storage::Error> {
        if self.cancel.is_cancelled() {
            return Err(storage::Error::Provider(provider_api::Error::cancelled()));
        }
        Ok(())
    }
}

fn capacity(quota: provider_api::QuotaState) -> AccountCapacity {
    match quota {
        provider_api::QuotaState::Finite { total_bytes, used_bytes } => {
            AccountCapacity::Known(total_bytes.saturating_sub(used_bytes))
        }
        provider_api::QuotaState::Unlimited { .. } => AccountCapacity::Unlimited,
        provider_api::QuotaState::Unknown { .. } => AccountCapacity::Unknown,
    }
}

pub(crate) async fn account_spaces(
    state: &CoreState,
    providers: &[(AccountId, Arc<dyn StorageProvider>)],
) -> Result<Vec<AccountSpace>, AppError> {
    let mut spaces = Vec::with_capacity(providers.len());
    for (priority, (account_id, provider)) in providers.iter().enumerate() {
        let record = state.db.account(*account_id)?.ok_or(AppError::AccountNotFound)?;
        if record.status != AccountStatus::Active {
            continue;
        }
        let info = provider.account_info().await?;
        spaces.push(AccountSpace {
            account_id: *account_id,
            status: AccountStatus::Active,
            priority: u32::try_from(priority).unwrap_or(u32::MAX),
            capacity: capacity(info.quota),
            reserved_bytes: state.db.reserved_bytes(*account_id)?,
            headroom_bytes: state.config.placement_headroom(),
        });
    }
    Ok(spaces)
}

pub(crate) fn committed_part(file_id: FileId, part: &CommittedPart) -> PartRecord {
    PartRecord {
        file_id,
        part_index: PartIndex(part.part_index.0),
        byte_offset: part.byte_offset,
        byte_length: part.byte_length,
        account_id: part.account_id,
        provider_object_id: part.provider_object_id.clone(),
        cloud_object_name: part.cloud_object_name,
        provider_hash: part.provider_hash.clone(),
        app_hash: Some(part.app_hash.clone()),
        provider_modified_at: part.provider_modified_at.clone(),
        status: part.status,
    }
}

#[cfg(test)]
mod tests {

    use super::*;
    use storage::{DeleteJournal, OperationId};

    fn operation() -> OperationId {
        OperationId::from_bytes([7u8; 16])
    }

    fn file() -> FileId {
        FileId::from_uuid(uuid::Uuid::from_u128(9))
    }

    #[test]
    fn memory_journal_round_trips_and_lists() {
        let store = MemoryJournalStore::new();
        let journal =
            DeleteJournal::start(operation(), file(), Vec::new(), types::Timestamp { unix_ms: 1 });
        let record = JournalRecord::Delete(journal);
        store.save(&record).unwrap();
        assert!(store.load(&operation()).unwrap().is_some());
        assert_eq!(store.list().unwrap().len(), 1);
        store.remove(&operation()).unwrap();
        assert!(store.load(&operation()).unwrap().is_none());
    }

    #[test]
    fn memory_reservations_replace_release_and_list() {
        let store = MemoryReservations::new();
        let account = AccountId::from_uuid(uuid::Uuid::from_u128(3));
        store
            .set(&Reservation { transaction_id: operation(), account_id: account, bytes: 10 })
            .unwrap();
        store
            .set(&Reservation { transaction_id: operation(), account_id: account, bytes: 20 })
            .unwrap();
        let listed = store.list().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].bytes, 20);
        store.release(&operation(), &account).unwrap();
        assert!(store.list().unwrap().is_empty());
        store
            .set(&Reservation { transaction_id: operation(), account_id: account, bytes: 30 })
            .unwrap();
        store.release_transaction(&operation()).unwrap();
        assert!(store.list().unwrap().is_empty());
    }

    #[test]
    fn captured_commit_keeps_the_storage_change() {
        let commit = CapturedCommit::default();
        let change = StorageChange::DeleteMarked { operation_id: operation(), file_id: file() };
        commit.commit(&change).unwrap();
        assert!(matches!(commit.take(), Some(StorageChange::DeleteMarked { .. })));
        assert!(commit.take().is_none());
    }

    #[test]
    fn cancel_retry_stops_after_a_cancel() {
        let flag = provider_api::CancelFlag::new();
        let retry = CancelRetry { cancel: flag.clone() };
        assert!(retry.before_retry(1).is_ok());
        flag.set();
        assert!(retry.before_retry(1).is_err());
    }

    #[test]
    fn committed_parts_map_to_vault_parts() {
        let part = CommittedPart {
            part_index: PartIndex(0),
            byte_offset: 0,
            byte_length: 3,
            account_id: AccountId::from_uuid(uuid::Uuid::from_u128(4)),
            provider_object_id: types::ProviderObjectId::new("id".to_owned()).unwrap(),
            cloud_object_name: types::CloudObjectName::from_bytes([5u8; 16]),
            provider_hash: None,
            app_hash: types::AppHash { digest: vec![1u8; 32] },
            provider_modified_at: types::ProviderTimestamp::from_provider_string(
                "2026-01-01T00:00:00Z".to_owned(),
            ),
            status: types::PartStatus::Verified,
        };
        let record = committed_part(file(), &part);
        assert_eq!(record.file_id, file());
        assert_eq!(record.byte_length, 3);
        assert_eq!(record.status, types::PartStatus::Verified);
    }
}

#[cfg(test)]
mod durable_tests {
    use super::*;
    use storage::{DeleteJournal, DeleteState, OperationId, UploadJournal};

    fn operation() -> OperationId {
        OperationId::from_bytes([9u8; 16])
    }

    fn file() -> FileId {
        FileId::from_uuid(uuid::Uuid::from_u128(11))
    }

    #[test]
    fn database_journal_store_round_trips_and_marks_terminal_records() {
        let mut database = Database::open_in_memory().unwrap();
        let clock: Arc<dyn Clock> =
            Arc::new(testkit::build_manual_clock(1_700_000_000_000).unwrap());
        {
            let holder = Mutex::new(&mut database);
            let ports = DbStoragePorts::new(&holder, clock);
            let journal = DeleteJournal::start(
                operation(),
                file(),
                Vec::new(),
                types::Timestamp { unix_ms: 1 },
            );
            let record = JournalRecord::Delete(journal);
            ports.save(&record).unwrap();
            assert_eq!(ports.load(&operation()).unwrap(), Some(record.clone()));
            assert_eq!(storage::JournalStore::list(&ports).unwrap(), vec![record.clone()]);
            let mut done = record;
            if let JournalRecord::Delete(journal) = &mut done {
                journal.state = DeleteState::Done;
            }
            ports.save(&done).unwrap();
            assert_eq!(ports.load(&operation()).unwrap(), Some(done));
            ports.remove(&operation()).unwrap();
            assert!(ports.load(&operation()).unwrap().is_none());
        }
        let entries = database.journal_entries(Some(JournalKind::Delete)).unwrap();
        assert!(entries.is_empty());
    }

    #[test]
    fn upload_journal_codec_preserves_plan_and_offsets() {
        let plan = storage::PlacementPlan {
            stored_size: 40,
            parts: vec![storage::PartPlan {
                part_index: types::PartIndex(0),
                byte_offset: 0,
                byte_length: 40,
                account_id: AccountId::from_uuid(uuid::Uuid::from_u128(12)),
            }],
        };
        let mut journal =
            UploadJournal::start(operation(), file(), &plan, types::Timestamp { unix_ms: 2 });
        journal.parts[0].confirmed_offset = 20;
        let record = JournalRecord::Upload(journal);
        let bytes = journal_codec::encode(&record).unwrap();
        assert_eq!(journal_codec::decode(&bytes).unwrap(), record);
    }
}

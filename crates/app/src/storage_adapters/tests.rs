use std::time::Duration;

use super::*;
use storage::{DeleteJournal, OperationId};

impl CapturedCommit {
    pub(crate) fn take(&self) -> Option<StorageChange> {
        self.inner.lock().ok().and_then(|mut inner| inner.take())
    }
}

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

#[tokio::test(start_paused = true)]
async fn cancel_retry_stops_after_a_cancel() {
    let flag = provider_api::CancelFlag::new();
    let retry = CancelRetry { cancel: flag.clone() };
    let started = tokio::time::Instant::now();
    retry.before_retry(1_000).await.expect("waits for the delay");
    assert!(started.elapsed() >= Duration::from_millis(1_000));
    flag.set();
    let error = retry.before_retry(1_000).await.expect_err("cancelled");
    assert!(error.is_cancelled());
    assert_eq!(error.code(), "storage.transfer.cancelled");
    assert_eq!(error.stable_kind(), types::ErrorKind::UserActionRequired);
}

#[tokio::test(start_paused = true)]
async fn cleanup_retry_waits_the_full_delay_without_a_cancel_check() {
    let retry = CleanupRetry;
    let started = tokio::time::Instant::now();
    retry.before_retry(2_500).await.expect("waits for the delay");
    assert!(started.elapsed() >= Duration::from_millis(2_500));
}

#[tokio::test(start_paused = true)]
async fn cancel_retry_cancels_during_the_wait() {
    let flag = provider_api::CancelFlag::new();
    let retry = CancelRetry { cancel: flag.clone() };
    let started = tokio::time::Instant::now();
    let wait = tokio::spawn(async move { retry.before_retry(10_000).await });
    tokio::time::advance(Duration::from_millis(100)).await;
    flag.set();
    let result = wait.await.expect("join");
    let error = result.expect_err("cancelled");
    assert!(error.is_cancelled());
    assert!(started.elapsed() >= Duration::from_millis(100));
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "a cancel must interrupt the wait within one bounded slice"
    );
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

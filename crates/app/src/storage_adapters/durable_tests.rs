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
    let database = Database::open_in_memory().unwrap();
    let clock: Arc<dyn Clock> = Arc::new(testkit::build_manual_clock(1_700_000_000_000).unwrap());
    {
        let ports = DbStoragePorts::new(database.clone(), clock);
        let journal =
            DeleteJournal::start(operation(), file(), Vec::new(), types::Timestamp { unix_ms: 1 });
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
fn database_journal_store_finalizes_an_applied_complete_upload() {
    let database = Database::open_in_memory().unwrap();
    let clock: Arc<dyn Clock> = Arc::new(testkit::build_manual_clock(1_700_000_000_000).unwrap());
    let ports = DbStoragePorts::new(database.clone(), clock);
    let request = types::RequestId::from_uuid(uuid::Uuid::from_bytes(*operation().as_bytes()));
    let at = types::Timestamp { unix_ms: 1 };
    let plan = storage::PlacementPlan { stored_size: 0, parts: Vec::new() };
    let mut journal = UploadJournal::start(operation(), file(), &plan, at);
    journal.state = storage::UploadState::VaultCommitted;
    {
        let payload = journal_codec::encode(&JournalRecord::Upload(journal.clone())).unwrap();
        let mut database = database.clone();
        database.append_journal(request, JournalKind::Upload, &payload, at).unwrap();
        database.mark_journal_applied(request, at).unwrap();
    }
    journal.state = storage::UploadState::Complete;
    ports.save(&JournalRecord::Upload(journal)).unwrap();
    assert!(database.journal_entry(request).unwrap().is_none());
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

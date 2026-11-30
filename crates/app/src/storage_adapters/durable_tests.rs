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
    let clock: Arc<dyn Clock> = Arc::new(testkit::build_manual_clock(1_700_000_000_000).unwrap());
    {
        let holder = Mutex::new(&mut database);
        let ports = DbStoragePorts::new(&holder, clock);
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

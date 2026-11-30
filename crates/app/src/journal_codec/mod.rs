mod key;
mod storage;

pub(crate) use key::{
    decode_key_journal_full, encode_key_journal, encode_key_journal_with_previous,
};
pub(crate) use storage::{decode, encode, journal_is_terminal};

#[cfg(test)]
mod tests {
    use super::*;
    use ::storage::{
        DeleteJournal, DeleteState, DownloadJournal, JournalRecord, MigrationSegment, OperationId,
        RelocationJournal, RelocationKind,
    };
    use types::{AccountId, DeviceId, FileId, PartIndex, Timestamp};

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

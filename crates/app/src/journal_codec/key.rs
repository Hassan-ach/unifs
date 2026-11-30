use serde::{Deserialize, Serialize};

use crate::error::AppError;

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
    .map_err(|_| AppError::Storage(storage::Error::JournalStore))?;
    Ok(bytes)
}

pub(crate) fn decode_key_journal_full(
    bytes: &[u8],
) -> Result<(String, Vec<String>, Vec<String>), AppError> {
    let mut cursor = bytes;
    let wire: WireKeyJournal = ciborium::de::from_reader(&mut cursor)
        .map_err(|_| AppError::Storage(storage::Error::JournalStore))?;
    if !cursor.is_empty() {
        return Err(AppError::Storage(storage::Error::JournalStore));
    }
    Ok((wire.state, wire.lookup_ids, wire.previous_lookup_ids))
}

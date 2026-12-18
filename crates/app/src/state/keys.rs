use std::sync::Arc;

use credstore::SecretBytes as StoreSecret;
use crypto::{decode_keys_blob, encode_keys_blob, EnvelopeKeys};
use support::Clock;

use crate::error::AppError;

use super::{CoreState, PendingKeyJournal};

#[derive(Clone)]
pub(crate) struct KeyJournal {
    db: db::Database,
    clock: Arc<dyn Clock>,
}

impl KeyJournal {
    pub(crate) fn new(db: db::Database, clock: Arc<dyn Clock>) -> Self {
        Self { db, clock }
    }

    pub(crate) fn database(&self) -> db::Database {
        self.db.clone()
    }

    pub(crate) fn persist(
        &self,
        operation_id: types::RequestId,
        kind: db::JournalKind,
        state: &str,
        lookup_ids: &[String],
        previous_lookup_ids: &[String],
    ) -> Result<(), AppError> {
        let payload = crate::journal_codec::encode_key_journal_with_previous(
            state,
            lookup_ids,
            previous_lookup_ids,
        )?;
        let now = self.clock.now()?;
        let mut db = self.db.clone();
        match db.journal_entry(operation_id)? {
            Some(entry) => {
                let at =
                    if now.unix_ms < entry.updated_at.unix_ms { entry.updated_at } else { now };
                db.update_journal_payload(operation_id, &payload, at)?;
            }
            None => db.append_journal(operation_id, kind, &payload, now)?,
        }
        Ok(())
    }

    pub(crate) fn finish(
        &self,
        operation_id: types::RequestId,
        kind: db::JournalKind,
        state: &str,
        lookup_ids: &[String],
    ) -> Result<(), AppError> {
        let payload = crate::journal_codec::encode_key_journal(state, lookup_ids)?;
        let now = self.clock.now()?;
        let mut db = self.db.clone();
        let at = match db.journal_entry(operation_id)? {
            Some(entry) => {
                let at =
                    if now.unix_ms < entry.updated_at.unix_ms { entry.updated_at } else { now };
                db.update_journal_payload(operation_id, &payload, at)?;
                at
            }
            None => {
                db.append_journal(operation_id, kind, &payload, now)?;
                now
            }
        };
        db.mark_journal_applied(operation_id, at)?;
        Ok(())
    }
}

impl CoreState {
    pub(crate) fn key_journal(&self) -> KeyJournal {
        KeyJournal::new(self.db.clone(), Arc::clone(&self.clock))
    }

    pub(crate) fn save_keys(&mut self, keys: &EnvelopeKeys) -> Result<(), AppError> {
        let blob = encode_keys_blob(keys)?;
        if self.settings.password_at_launch {
            if self.credstore.delete(&self.key_slot()).is_err() {
                tracing::warn!("the stored key blob could not be removed");
            }
        } else {
            let store_blob = StoreSecret::new(blob.expose().to_vec());
            match self.credstore.store(&self.key_slot(), &store_blob) {
                Ok(()) => self.credstore_available = true,
                Err(error) => {
                    self.credstore_available = false;
                    tracing::warn!(
                        error = %error,
                        "the key blob could not be stored in the credential store"
                    );
                }
            }
        }
        self.key_blob = Some(blob);
        Ok(())
    }

    pub(crate) fn persist_key_journal(
        &mut self,
        operation_id: types::RequestId,
        kind: db::JournalKind,
        state: &str,
        lookup_ids: &[String],
    ) -> Result<(), AppError> {
        self.persist_key_journal_with_previous(operation_id, kind, state, lookup_ids, &[])
    }

    pub(crate) fn persist_key_journal_with_previous(
        &mut self,
        operation_id: types::RequestId,
        kind: db::JournalKind,
        state: &str,
        lookup_ids: &[String],
        previous_lookup_ids: &[String],
    ) -> Result<(), AppError> {
        self.key_journal().persist(operation_id, kind, state, lookup_ids, previous_lookup_ids)
    }

    pub(crate) fn finish_key_journal(
        &mut self,
        operation_id: types::RequestId,
        kind: db::JournalKind,
        state: &str,
        lookup_ids: &[String],
    ) -> Result<(), AppError> {
        self.key_journal().finish(operation_id, kind, state, lookup_ids)
    }

    pub(crate) fn pending_key_journal(
        &self,
        kind: db::JournalKind,
    ) -> Result<Option<(types::RequestId, String, Vec<String>)>, AppError> {
        Ok(self
            .pending_key_journal_full(kind)?
            .map(|(request, state, lookups, _)| (request, state, lookups)))
    }

    pub(crate) fn pending_key_journal_full(
        &self,
        kind: db::JournalKind,
    ) -> Result<Option<PendingKeyJournal>, AppError> {
        for entry in self.db.journal_entries(Some(kind))? {
            if entry.state == db::JournalState::Pending {
                let (state, lookups, previous) =
                    crate::journal_codec::decode_key_journal_full(&entry.payload)?;
                return Ok(Some((entry.operation_id, state, lookups, previous)));
            }
        }
        Ok(None)
    }

    pub(crate) fn load_keys(&self) -> Result<EnvelopeKeys, AppError> {
        if self.credstore_available && !self.settings.password_at_launch {
            if let Ok(Some(bytes)) = self.credstore.load(&self.key_slot()) {
                return decode_keys_blob(bytes.as_bytes()).map_err(AppError::Crypto);
            }
        }
        let blob = self.key_blob.as_ref().ok_or(AppError::VaultLocked)?;
        decode_keys_blob(blob.expose()).map_err(AppError::Crypto)
    }
}

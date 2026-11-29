use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::{Mutex, MutexGuard};

use zeroize::Zeroize;

use crate::{CredStore, CredentialSlot, Error, SecretBytes, MAX_SECRET_BYTES};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CredStoreOperation {
    Probe,
    Store,
    Load,
    Delete,
}

pub struct MemoryCredStore {
    available: bool,
    faults: BTreeSet<CredStoreOperation>,
    entries: Mutex<BTreeMap<String, Vec<u8>>>,
}

impl fmt::Debug for MemoryCredStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemoryCredStore")
            .field("available", &self.available)
            .field("faults", &self.faults)
            .finish_non_exhaustive()
    }
}

impl Default for MemoryCredStore {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryCredStore {
    #[must_use]
    pub fn new() -> Self {
        Self { available: true, faults: BTreeSet::new(), entries: Mutex::new(BTreeMap::new()) }
    }

    #[must_use]
    pub fn unavailable() -> Self {
        Self { available: false, faults: BTreeSet::new(), entries: Mutex::new(BTreeMap::new()) }
    }

    #[must_use]
    pub fn with_fault(mut self, operation: CredStoreOperation) -> Self {
        self.faults.insert(operation);
        self
    }

    fn entries(&self) -> Result<MutexGuard<'_, BTreeMap<String, Vec<u8>>>, Error> {
        self.entries.lock().map_err(|_| Error::internal_lock())
    }

    /// Logical slot keys currently held, without credential bytes.
    #[cfg(feature = "test-util")]
    pub fn logical_keys(&self) -> Result<Vec<String>, Error> {
        self.entries().map(|entries| entries.keys().cloned().collect())
    }

    fn ensure_ready(&self, operation: CredStoreOperation) -> Result<(), Error> {
        if !self.available {
            return Err(Error::unavailable());
        }
        if self.faults.contains(&operation) {
            return Err(Error::operation_failed());
        }
        Ok(())
    }
}

impl CredStore for MemoryCredStore {
    fn probe(&self) -> Result<(), Error> {
        self.ensure_ready(CredStoreOperation::Probe)?;
        drop(self.entries()?);
        Ok(())
    }

    fn store(&self, slot: &CredentialSlot, secret: &SecretBytes) -> Result<(), Error> {
        self.ensure_ready(CredStoreOperation::Store)?;
        if secret.len() > MAX_SECRET_BYTES {
            return Err(Error::payload_too_large(secret.len() as u64, MAX_SECRET_BYTES as u64));
        }
        let mut entries = self.entries()?;
        if let Some(mut previous) = entries.insert(slot.logical_key(), secret.as_bytes().to_vec()) {
            previous.zeroize();
        }
        Ok(())
    }

    fn load(&self, slot: &CredentialSlot) -> Result<Option<SecretBytes>, Error> {
        self.ensure_ready(CredStoreOperation::Load)?;
        let entries = self.entries()?;
        Ok(entries.get(&slot.logical_key()).map(|bytes| SecretBytes::new(bytes.clone())))
    }

    fn delete(&self, slot: &CredentialSlot) -> Result<(), Error> {
        self.ensure_ready(CredStoreOperation::Delete)?;
        let mut entries = self.entries()?;
        if let Some(mut previous) = entries.remove(&slot.logical_key()) {
            previous.zeroize();
        }
        Ok(())
    }
}

impl Drop for MemoryCredStore {
    fn drop(&mut self) {
        if let Ok(mut entries) = self.entries.lock() {
            for bytes in entries.values_mut() {
                bytes.zeroize();
            }
        }
    }
}

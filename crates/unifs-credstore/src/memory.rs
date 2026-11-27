use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use zeroize::Zeroize;

use crate::{CredStore, CredentialSlot, Error, SecretBytes, MAX_SECRET_BYTES};

#[derive(Debug)]
pub struct MemoryCredStore {
    available: bool,
    entries: Mutex<BTreeMap<String, Vec<u8>>>,
}

impl Default for MemoryCredStore {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryCredStore {
    #[must_use]
    pub fn new() -> Self {
        Self { available: true, entries: Mutex::new(BTreeMap::new()) }
    }

    #[must_use]
    pub fn unavailable() -> Self {
        Self { available: false, entries: Mutex::new(BTreeMap::new()) }
    }

    fn entries(&self) -> Result<MutexGuard<'_, BTreeMap<String, Vec<u8>>>, Error> {
        self.entries.lock().map_err(|_| Error::internal_lock())
    }

    fn ensure_available(&self) -> Result<(), Error> {
        if self.available {
            Ok(())
        } else {
            Err(Error::unavailable())
        }
    }
}

impl CredStore for MemoryCredStore {
    fn probe(&self) -> Result<(), Error> {
        self.ensure_available()?;
        drop(self.entries()?);
        Ok(())
    }

    fn store(&self, slot: &CredentialSlot, secret: &SecretBytes) -> Result<(), Error> {
        self.ensure_available()?;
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
        self.ensure_available()?;
        let entries = self.entries()?;
        Ok(entries.get(&slot.logical_key()).map(|bytes| SecretBytes::new(bytes.clone())))
    }

    fn delete(&self, slot: &CredentialSlot) -> Result<(), Error> {
        self.ensure_available()?;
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

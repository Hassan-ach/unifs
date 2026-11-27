use keyring::Entry;
use zeroize::Zeroize;

use crate::{CredStore, CredentialSlot, Error, SecretBytes, MAX_SECRET_BYTES, SERVICE_NAME};

pub(crate) const PROBE_KEY_USER: &str = "__probe__";

pub(crate) fn classify_error(error: &keyring::Error) -> Error {
    match error {
        keyring::Error::NoStorageAccess(_) => Error::unavailable(),
        keyring::Error::BadEncoding(_) | keyring::Error::Ambiguous(_) => Error::entry_corrupt(),
        _ => Error::operation_failed(),
    }
}

pub(crate) fn entry_for(slot: &CredentialSlot) -> Result<Entry, Error> {
    Entry::new(SERVICE_NAME, &slot.store_user()).map_err(|error| classify_error(&error))
}

fn probe_entry() -> Result<Entry, Error> {
    Entry::new(SERVICE_NAME, PROBE_KEY_USER).map_err(|error| classify_error(&error))
}

#[derive(Debug, Default, Clone, Copy)]
pub struct KeyringCredStore;

impl KeyringCredStore {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl CredStore for KeyringCredStore {
    fn probe(&self) -> Result<(), Error> {
        match probe_entry()?.get_secret() {
            Ok(mut bytes) => {
                bytes.zeroize();
                Ok(())
            }
            Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(classify_error(&error)),
        }
    }

    fn store(&self, slot: &CredentialSlot, secret: &SecretBytes) -> Result<(), Error> {
        if secret.len() > MAX_SECRET_BYTES {
            return Err(Error::payload_too_large(secret.len() as u64, MAX_SECRET_BYTES as u64));
        }
        entry_for(slot)?.set_secret(secret.as_bytes()).map_err(|error| classify_error(&error))
    }

    fn load(&self, slot: &CredentialSlot) -> Result<Option<SecretBytes>, Error> {
        match entry_for(slot)?.get_secret() {
            Ok(bytes) => Ok(Some(SecretBytes::new(bytes))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(classify_error(&error)),
        }
    }

    fn delete(&self, slot: &CredentialSlot) -> Result<(), Error> {
        match entry_for(slot)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(classify_error(&error)),
        }
    }
}

use crate::{CredentialSlot, Error, SecretBytes};

pub trait CredStore: Send + Sync {
    fn probe(&self) -> Result<(), Error>;

    fn store(&self, slot: &CredentialSlot, secret: &SecretBytes) -> Result<(), Error>;

    fn load(&self, slot: &CredentialSlot) -> Result<Option<SecretBytes>, Error>;

    fn delete(&self, slot: &CredentialSlot) -> Result<(), Error>;
}

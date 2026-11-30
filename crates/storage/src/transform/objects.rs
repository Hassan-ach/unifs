use crypto::ContainerContentType;
use types::FileId;

use crate::error::Error;

use super::container_transform::binding_for;
use super::{ObjectDecoder, ObjectEncoder};

pub(super) struct PlainEncoder {
    pub(super) plaintext_size: u64,
    pub(super) produced: u64,
}

impl ObjectEncoder for PlainEncoder {
    fn push(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, Error> {
        self.produced = self
            .produced
            .checked_add(u64::try_from(plaintext.len()).map_err(|_| Error::InvalidLayout)?)
            .ok_or(Error::InvalidLayout)?;
        if self.produced > self.plaintext_size {
            return Err(Error::InvalidLayout);
        }
        Ok(plaintext.to_vec())
    }

    fn finish(&mut self) -> Result<Vec<u8>, Error> {
        if self.produced != self.plaintext_size {
            return Err(Error::InvalidLayout);
        }
        Ok(Vec::new())
    }
}

pub(super) struct EncryptedEncoder {
    pub(super) inner: crypto::ContainerEncoder,
    pub(super) plaintext_size: u64,
    pub(super) produced: u64,
}

impl ObjectEncoder for EncryptedEncoder {
    fn push(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, Error> {
        self.produced = self
            .produced
            .checked_add(u64::try_from(plaintext.len()).map_err(|_| Error::InvalidLayout)?)
            .ok_or(Error::InvalidLayout)?;
        if self.produced > self.plaintext_size {
            return Err(Error::InvalidLayout);
        }
        Ok(self.inner.push(plaintext)?)
    }

    fn finish(&mut self) -> Result<Vec<u8>, Error> {
        if self.produced != self.plaintext_size {
            return Err(Error::InvalidLayout);
        }
        Ok(self.inner.finish()?)
    }
}

pub(super) struct PlainDecoder {
    pub(super) plaintext_size: u64,
    pub(super) produced: u64,
}

impl ObjectDecoder for PlainDecoder {
    fn push(&mut self, stored: &[u8]) -> Result<Vec<u8>, Error> {
        self.produced = self
            .produced
            .checked_add(u64::try_from(stored.len()).map_err(|_| Error::InvalidLayout)?)
            .ok_or(Error::InvalidLayout)?;
        if self.produced > self.plaintext_size {
            return Err(Error::StoredSizeMismatch {
                expected: self.plaintext_size,
                actual: self.produced,
            });
        }
        Ok(stored.to_vec())
    }

    fn finish(&mut self) -> Result<Vec<u8>, Error> {
        if self.produced != self.plaintext_size {
            return Err(Error::StoredSizeMismatch {
                expected: self.plaintext_size,
                actual: self.produced,
            });
        }
        Ok(Vec::new())
    }
}

pub(super) struct EncryptedDecoder {
    pub(super) inner: crypto::ContainerDecoder,
    pub(super) file_id: FileId,
    pub(super) plaintext_size: u64,
    pub(super) produced: u64,
    pub(super) binding_verified: bool,
}

impl EncryptedDecoder {
    fn verify_binding(&mut self) -> Result<(), Error> {
        if self.binding_verified {
            return Ok(());
        }
        let Some(header) = self.inner.header() else {
            return Ok(());
        };
        header.verify_binding(ContainerContentType::File, binding_for(&self.file_id), 0)?;
        self.binding_verified = true;
        Ok(())
    }

    fn count(&mut self, plaintext: &[u8]) -> Result<(), Error> {
        self.produced = self
            .produced
            .checked_add(u64::try_from(plaintext.len()).map_err(|_| Error::InvalidLayout)?)
            .ok_or(Error::InvalidLayout)?;
        Ok(())
    }
}

impl ObjectDecoder for EncryptedDecoder {
    fn push(&mut self, stored: &[u8]) -> Result<Vec<u8>, Error> {
        let plaintext = self.inner.push(stored)?;
        self.verify_binding()?;
        self.count(&plaintext)?;
        Ok(plaintext)
    }

    fn finish(&mut self) -> Result<Vec<u8>, Error> {
        let plaintext = self.inner.finish()?;
        self.verify_binding()?;
        self.count(&plaintext)?;
        if self.produced != self.plaintext_size {
            return Err(Error::StoredSizeMismatch {
                expected: self.plaintext_size,
                actual: self.produced,
            });
        }
        Ok(plaintext)
    }
}

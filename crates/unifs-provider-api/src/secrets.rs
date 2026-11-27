use std::fmt;

use zeroize::{Zeroize, Zeroizing};

use crate::error::Error;

pub const CREDENTIALS_MAX_LEN: usize = 4096;
pub const UPLOAD_TOKEN_MAX_LEN: usize = 8192;

#[derive(Clone, PartialEq, Eq)]
pub struct Credentials(Zeroizing<Vec<u8>>);

impl Credentials {
    #[must_use = "parse errors must be handled"]
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.is_empty() {
            return Err(Error::credentials_empty(
                0,
                u64::try_from(CREDENTIALS_MAX_LEN).unwrap_or(u64::MAX),
            ));
        }
        if bytes.len() > CREDENTIALS_MAX_LEN {
            return Err(Error::credentials_too_long(
                u64::try_from(bytes.len()).unwrap_or(u64::MAX),
                u64::try_from(CREDENTIALS_MAX_LEN).unwrap_or(u64::MAX),
            ));
        }
        Ok(Self(Zeroizing::new(bytes.to_vec())))
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.0.as_slice()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn wipe(&mut self) {
        for byte in self.0.iter_mut() {
            byte.zeroize();
        }
    }
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct UploadToken(Zeroizing<Vec<u8>>);

impl UploadToken {
    #[must_use = "parse errors must be handled"]
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.is_empty() {
            return Err(Error::upload_token_empty(
                0,
                u64::try_from(UPLOAD_TOKEN_MAX_LEN).unwrap_or(u64::MAX),
            ));
        }
        if bytes.len() > UPLOAD_TOKEN_MAX_LEN {
            return Err(Error::upload_token_too_long(
                u64::try_from(bytes.len()).unwrap_or(u64::MAX),
                u64::try_from(UPLOAD_TOKEN_MAX_LEN).unwrap_or(u64::MAX),
            ));
        }
        Ok(Self(Zeroizing::new(bytes.to_vec())))
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.0.as_slice()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn wipe(&mut self) {
        for byte in self.0.iter_mut() {
            byte.zeroize();
        }
    }
}

impl fmt::Debug for UploadToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

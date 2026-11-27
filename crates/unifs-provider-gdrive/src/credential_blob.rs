use std::fmt;

use unifs_provider_api::{validate_credentials, Error, CREDENTIALS_MAX_LEN};
use zeroize::{Zeroize, Zeroizing};

use crate::cbor::{decode_versioned, encode_versioned};

const MAX_REFRESH_TOKEN_LEN: usize = 4095;

#[derive(Clone)]
pub struct CredentialBlob {
    bytes: Zeroizing<Vec<u8>>,
    refresh_token: Zeroizing<String>,
}

impl CredentialBlob {
    pub fn encode_refresh_token(refresh_token: &str) -> Result<Self, Error> {
        if refresh_token.is_empty() {
            return Err(Error::credentials_rejected());
        }
        if refresh_token.len() > MAX_REFRESH_TOKEN_LEN {
            return Err(Error::credentials_too_long(
                length_as_u64(refresh_token.len()),
                length_as_u64(MAX_REFRESH_TOKEN_LEN),
            ));
        }
        let bytes = encode_versioned(refresh_token).ok_or_else(Error::credentials_rejected)?;
        if bytes.len() > CREDENTIALS_MAX_LEN {
            return Err(Error::credentials_too_long(
                length_as_u64(bytes.len()),
                length_as_u64(CREDENTIALS_MAX_LEN),
            ));
        }
        Ok(Self {
            bytes: Zeroizing::new(bytes),
            refresh_token: Zeroizing::new(refresh_token.to_owned()),
        })
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        validate_credentials(bytes)?;
        let refresh_token =
            decode_versioned::<String>(bytes).ok_or_else(Error::credentials_rejected)?;
        if refresh_token.is_empty() {
            return Err(Error::credentials_rejected());
        }
        Ok(Self {
            bytes: Zeroizing::new(bytes.to_vec()),
            refresh_token: Zeroizing::new(refresh_token),
        })
    }

    #[must_use]
    pub fn refresh_token(&self) -> &str {
        self.refresh_token.as_str()
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.bytes.as_slice()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn wipe(&mut self) {
        for byte in self.bytes.iter_mut() {
            byte.zeroize();
        }
        self.refresh_token.zeroize();
    }
}

impl fmt::Debug for CredentialBlob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

fn length_as_u64(length: usize) -> u64 {
    u64::try_from(length).unwrap_or(u64::MAX)
}

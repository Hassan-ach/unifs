use std::fmt;

use unifs_provider_api::{validate_upload_token, Error, UploadToken, UPLOAD_TOKEN_MAX_LEN};
use zeroize::{Zeroize, Zeroizing};

use crate::cbor::{decode_versioned, encode_versioned};

#[derive(Clone, PartialEq, Eq)]
pub struct SessionToken {
    upload_token: UploadToken,
    session_uri: Zeroizing<String>,
}

impl SessionToken {
    pub fn encode_session_uri(session_uri: &str) -> Result<Self, Error> {
        let bytes = encode_versioned(session_uri).ok_or_else(Error::upload_session_missing)?;
        if bytes.len() > UPLOAD_TOKEN_MAX_LEN {
            return Err(Error::upload_token_too_long(
                length_as_u64(bytes.len()),
                length_as_u64(UPLOAD_TOKEN_MAX_LEN),
            ));
        }
        Ok(Self {
            upload_token: UploadToken::from_bytes(&bytes)?,
            session_uri: Zeroizing::new(session_uri.to_owned()),
        })
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let upload_token = validate_upload_token(bytes)?;
        let session_uri = decode_versioned(bytes).ok_or_else(Error::upload_session_missing)?;
        Ok(Self { upload_token, session_uri })
    }

    #[must_use]
    pub fn session_uri(&self) -> &str {
        self.session_uri.as_str()
    }

    #[must_use]
    pub fn as_upload_token(&self) -> &UploadToken {
        &self.upload_token
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.upload_token.bytes()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.upload_token.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.upload_token.is_empty()
    }

    pub fn wipe(&mut self) {
        self.upload_token.wipe();
        self.session_uri.zeroize();
    }
}

impl fmt::Debug for SessionToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

fn length_as_u64(length: usize) -> u64 {
    u64::try_from(length).unwrap_or(u64::MAX)
}

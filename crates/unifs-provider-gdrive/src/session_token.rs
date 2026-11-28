use std::fmt;

use serde::{Deserialize, Serialize};
use unifs_provider_api::{validate_upload_token, Error, UploadToken, UPLOAD_TOKEN_MAX_LEN};
use zeroize::{Zeroize, Zeroizing};

use crate::cbor::{decode_versioned, encode_versioned};

#[derive(Deserialize, Serialize)]
struct SessionPayload {
    session_uri: String,
    total_size: u64,
}

#[derive(Clone)]
pub struct SessionToken {
    upload_token: UploadToken,
    session_uri: Zeroizing<String>,
    total_size: u64,
}

impl SessionToken {
    pub fn encode(session_uri: &str, total_size: u64) -> Result<Self, Error> {
        if session_uri.is_empty() {
            return Err(Error::upload_session_missing());
        }
        let mut payload = SessionPayload { session_uri: session_uri.to_owned(), total_size };
        let encoded = encode_versioned(&payload);
        payload.session_uri.zeroize();
        let bytes = encoded.ok_or_else(Error::upload_session_missing)?;
        if bytes.len() > UPLOAD_TOKEN_MAX_LEN {
            return Err(Error::upload_token_too_long(
                length_as_u64(bytes.len()),
                length_as_u64(UPLOAD_TOKEN_MAX_LEN),
            ));
        }
        Ok(Self {
            upload_token: UploadToken::from_bytes(&bytes)?,
            session_uri: Zeroizing::new(session_uri.to_owned()),
            total_size,
        })
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let upload_token = validate_upload_token(bytes)?;
        let payload: SessionPayload =
            decode_versioned(bytes).ok_or_else(Error::upload_session_missing)?;
        if payload.session_uri.is_empty() {
            return Err(Error::upload_session_missing());
        }
        Ok(Self {
            upload_token,
            session_uri: Zeroizing::new(payload.session_uri),
            total_size: payload.total_size,
        })
    }

    #[must_use]
    pub fn session_uri(&self) -> &str {
        self.session_uri.as_str()
    }

    #[must_use]
    pub fn total_size(&self) -> u64 {
        self.total_size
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

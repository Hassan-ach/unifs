//! Pure validation shared by provider implementations (specs/unifs-provider-api.md §4.1).

use crate::error::Error;
use crate::secrets::{Credentials, UploadToken};

/// Accepts 1 to 4096 opaque credential bytes (spec §4.1).
#[must_use = "parse errors must be handled"]
pub fn validate_credentials(bytes: &[u8]) -> Result<Credentials, Error> {
    Credentials::from_bytes(bytes)
}

/// Accepts 1 to 8192 opaque upload-token bytes (spec §4.1).
#[must_use = "parse errors must be handled"]
pub fn validate_upload_token(bytes: &[u8]) -> Result<UploadToken, Error> {
    UploadToken::from_bytes(bytes)
}

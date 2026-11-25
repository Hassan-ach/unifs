//! ProviderFactory, StorageProvider, AuthHost, provider types.
//!
//! Detailed behavior: [specs/unifs-provider-api.md](../../specs/unifs-provider-api.md).
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod error;
mod secrets;
mod validate;

pub use error::{error_kind_of, retry_after_ms, Error, ErrorContext};
pub use secrets::{Credentials, UploadToken, CREDENTIALS_MAX_LEN, UPLOAD_TOKEN_MAX_LEN};
pub use validate::{validate_credentials, validate_upload_token};

//! ProviderFactory, StorageProvider, AuthHost, provider types.
//!
//! Detailed behavior: [specs/unifs-provider-api.md](../../specs/unifs-provider-api.md).
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod error;
mod rules;
mod secrets;
mod traits;
mod validate;
mod values;

pub use error::{error_kind_of, retry_after_ms, Error, ErrorContext};
pub use rules::{
    confirmed_offset_accepted, download_plan, earliest_objects, piece_accepted, quota_vault_fields,
    validate_chunk_size, validate_find_result,
};
pub use secrets::{Credentials, UploadToken, CREDENTIALS_MAX_LEN, UPLOAD_TOKEN_MAX_LEN};
pub use traits::{
    AccountInfo, AuthHost, CancelFlag, ConnectedAccount, DownloadBody, LocationKind,
    ProviderFactory, ProviderFuture, StorageProvider, UploadSession,
};
pub use unifs_support::Clock;
pub use unifs_types::{
    ErrorKind, ProviderChecksumAlg, ProviderHash, ProviderId, ProviderObjectId, ProviderTimestamp,
};
pub use validate::{
    validate_browser_url, validate_capabilities, validate_credentials, validate_display_identifier,
    validate_list_page, validate_mime_type, validate_object_info, validate_object_name,
    validate_page_request, validate_upload_token,
};
pub use values::{
    BrowserUrl, ByteRange, Capabilities, DisplayIdentifier, DownloadPlan, ListPage, MimeType,
    ObjectInfo, ObjectName, PageRequest, QuotaState, BROWSER_URL_MAX_LEN,
    DISPLAY_IDENTIFIER_MAX_CHARS, DOWNLOAD_CHUNK_MAX, MIME_TYPE_MAX_LEN, OBJECT_NAME_MAX_LEN,
    PAGE_SIZE_MAX, PAGE_TOKEN_MAX_LEN,
};

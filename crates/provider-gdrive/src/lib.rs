#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
#![forbid(unsafe_code)]

mod auth;
mod body;
mod cbor;
mod config;
mod credential_blob;
mod display;
mod download;
mod drive;
mod error_map;
mod factory;
mod provider;
mod q;
mod quota;
mod range;
mod rate_limit;
mod session_token;
mod token;
mod upload;

pub use config::{
    FolderNames, GDriveConfig, GDRIVE_API_BASE_URL, GDRIVE_CONSENT_BASE_URL,
    GDRIVE_PIECE_ALIGNMENT, GDRIVE_TOKEN_BASE_URL,
};
pub use credential_blob::CredentialBlob;
pub use display::pick_display_identifier;
pub use error_map::{
    map_drive_error, map_drive_error_with_retry, map_network_error, map_oauth_error,
    map_token_exchange_error, DriveOperation,
};
pub use factory::GDriveFactory;
pub use q::{q_escape_literal, q_escape_name_eq, q_escape_parent};
pub use quota::map_quota;
pub use range::parse_308_range;
pub use rate_limit::{
    record_upload_success, should_escalate_rate_limit, UploadRateLimitState,
    ESCALATED_RETRY_AFTER_MS, ESCALATION_MIN_CONSECUTIVE_UPLOADS, ESCALATION_MIN_STREAK_MS,
};
pub use session_token::SessionToken;

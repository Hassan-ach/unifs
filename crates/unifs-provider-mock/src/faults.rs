//! One-shot armed faults (spec §4.4, §7.3).

use unifs_provider_api::{Error, CREDENTIALS_MAX_LEN, PAGE_TOKEN_MAX_LEN, UPLOAD_TOKEN_MAX_LEN};

/// One armed one-shot fault waiting for the next matching operation (spec §4.4).
pub(crate) struct Arm {
    pub(crate) operation: &'static str,
    pub(crate) error: Error,
}

/// The operations and the codes an `arm_failure` may use (spec §7.3).
const ALLOWED: &[(&str, &[&str])] = &[
    (
        "authorize",
        &[
            "provider.cancelled",
            "provider.authorize.browser_failed",
            "provider.authorize.url_invalid",
            "provider.auth.expired",
            "provider.rate_limited",
            "provider.quota_exceeded",
            "provider.transient",
            "provider.display_identifier.invalid",
            "provider.credentials.empty",
            "provider.credentials.too_long",
        ],
    ),
    ("capabilities", &["provider.capabilities.alignment"]),
    (
        "account_info",
        &[
            "provider.auth.expired",
            "provider.rate_limited",
            "provider.transient",
            "provider.display_identifier.invalid",
        ],
    ),
    (
        "ensure_location",
        &[
            "provider.auth.expired",
            "provider.rate_limited",
            "provider.quota_exceeded",
            "provider.transient",
            "provider.object_id.invalid",
        ],
    ),
    (
        "begin_upload",
        &[
            "provider.object_name.invalid",
            "provider.mime_type.invalid",
            "provider.location.not_found",
            "provider.auth.expired",
            "provider.rate_limited",
            "provider.quota_exceeded",
            "provider.transient",
        ],
    ),
    (
        "resume_upload",
        &[
            "provider.upload_token.empty",
            "provider.upload_token.too_long",
            "provider.upload.session_missing",
            "provider.auth.expired",
            "provider.transient",
        ],
    ),
    (
        "confirmed_offset",
        &[
            "provider.upload.session_missing",
            "provider.upload.confirmed_offset",
            "provider.auth.expired",
            "provider.transient",
        ],
    ),
    (
        "send_piece",
        &[
            "provider.cancelled",
            "provider.upload.piece_rule",
            "provider.upload.offset_mismatch",
            "provider.upload.session_missing",
            "provider.auth.expired",
            "provider.rate_limited",
            "provider.quota_exceeded",
            "provider.transient",
        ],
    ),
    (
        "finish",
        &[
            "provider.upload.incomplete",
            "provider.upload.session_missing",
            "provider.checksum.invalid",
            "provider.auth.expired",
            "provider.rate_limited",
            "provider.transient",
            "provider.object_id.invalid",
            "provider.object_name.invalid",
            "provider.object_info.timestamp",
        ],
    ),
    (
        "open_download",
        &[
            "provider.download.not_found",
            "provider.download.range_unsupported",
            "provider.download.range_empty",
            "provider.auth.expired",
            "provider.rate_limited",
            "provider.transient",
        ],
    ),
    (
        "read_chunk",
        &[
            "provider.cancelled",
            "provider.download.chunk_size",
            "provider.download.short",
            "provider.auth.expired",
            "provider.rate_limited",
            "provider.transient",
        ],
    ),
    (
        "stat",
        &[
            "provider.stat.not_found",
            "provider.auth.expired",
            "provider.rate_limited",
            "provider.transient",
            "provider.object_id.invalid",
            "provider.object_name.invalid",
            "provider.object_info.timestamp",
            "provider.checksum.invalid",
        ],
    ),
    (
        "find_by_name",
        &[
            "provider.object_name.invalid",
            "provider.location.not_found",
            "provider.find.unsorted",
            "provider.find.duplicate_id",
            "provider.auth.expired",
            "provider.rate_limited",
            "provider.transient",
        ],
    ),
    (
        "list_page",
        &[
            "provider.cancelled",
            "provider.list.page_size",
            "provider.list.page_token.too_long",
            "provider.list.page_too_large",
            "provider.list.duplicate_id",
            "provider.location.not_found",
            "provider.auth.expired",
            "provider.rate_limited",
            "provider.transient",
        ],
    ),
    (
        "delete_object",
        &[
            "provider.delete.not_found",
            "provider.auth.expired",
            "provider.rate_limited",
            "provider.quota_exceeded",
            "provider.transient",
        ],
    ),
    ("revoke", &["provider.transient", "provider.rate_limited"]),
];

impl Arm {
    /// Builds one arm, refusing pairs outside section 7.3 with provider.internal.
    pub(crate) fn build(
        operation: &str,
        code: &str,
        retry_after_ms: Option<u64>,
    ) -> Result<Arm, Error> {
        let operation = ALLOWED
            .iter()
            .find(|(name, _)| *name == operation)
            .map(|(name, _)| *name)
            .ok_or_else(Error::internal)?;
        let allowed =
            ALLOWED.iter().any(|(name, codes)| *name == operation && codes.contains(&code));
        if !allowed {
            return Err(Error::internal());
        }
        // Retry-after is stored only for the rate and quota codes (spec §4.4).
        let retry_after = match code {
            "provider.rate_limited" | "provider.quota_exceeded" => retry_after_ms,
            _ => None,
        };
        Ok(Arm { operation, error: build_error(code, retry_after)? })
    }
}

/// Builds the catalog error for an armed code (spec §7.1: closed catalog).
fn build_error(code: &str, retry_after_ms: Option<u64>) -> Result<Error, Error> {
    let max_credentials = u64::try_from(CREDENTIALS_MAX_LEN).map_err(|_| Error::internal())?;
    let max_token = u64::try_from(UPLOAD_TOKEN_MAX_LEN).map_err(|_| Error::internal())?;
    let max_page_token = u64::try_from(PAGE_TOKEN_MAX_LEN).map_err(|_| Error::internal())?;
    let error = match code {
        "provider.cancelled" => Error::cancelled(),
        "provider.authorize.browser_failed" => Error::authorize_browser_failed(),
        "provider.authorize.url_invalid" => Error::authorize_url_invalid(),
        "provider.auth.expired" => Error::auth_expired(),
        "provider.rate_limited" => Error::rate_limited(retry_after_ms),
        "provider.quota_exceeded" => Error::quota_exceeded(retry_after_ms),
        "provider.transient" => Error::transient(),
        "provider.display_identifier.invalid" => Error::display_identifier_invalid(),
        "provider.credentials.empty" => Error::credentials_empty(0, max_credentials),
        "provider.credentials.too_long" => Error::credentials_too_long(0, max_credentials),
        "provider.upload_token.empty" => Error::upload_token_empty(0, max_token),
        "provider.upload_token.too_long" => Error::upload_token_too_long(0, max_token),
        "provider.object_name.invalid" => Error::object_name_invalid(),
        "provider.mime_type.invalid" => Error::mime_type_invalid(),
        "provider.object_id.invalid" => Error::object_id_invalid(),
        "provider.object_info.timestamp" => Error::object_info_timestamp(),
        "provider.checksum.invalid" => Error::checksum_invalid(),
        "provider.capabilities.alignment" => Error::capabilities_alignment(),
        "provider.upload.confirmed_offset" => Error::confirmed_offset("armed", 0, 0, 0),
        "provider.upload.piece_rule" => Error::piece_rule("armed", 0, 0, 0, 0),
        "provider.upload.offset_mismatch" => Error::upload_offset_mismatch(0, 0),
        "provider.upload.incomplete" => Error::upload_incomplete(0, 0),
        "provider.upload.session_missing" => Error::upload_session_missing(),
        "provider.find.unsorted" => Error::find_unsorted(),
        "provider.find.duplicate_id" => Error::find_duplicate_id(),
        "provider.list.page_size" => Error::list_page_size(0),
        "provider.list.page_token.too_long" => Error::list_page_token_too_long(0, max_page_token),
        "provider.list.page_too_large" => Error::list_page_too_large(),
        "provider.list.duplicate_id" => Error::list_duplicate_id(),
        "provider.download.range_unsupported" => Error::download_range_unsupported(),
        "provider.download.range_empty" => Error::download_range_empty(0),
        "provider.download.chunk_size" => Error::download_chunk_size(0),
        "provider.download.short" => Error::download_short(),
        "provider.stat.not_found" => Error::stat_not_found(),
        "provider.delete.not_found" => Error::delete_not_found(),
        "provider.download.not_found" => Error::download_not_found(),
        "provider.location.not_found" => Error::location_not_found(),
        // Every allowed code has a build arm; this is defensive completeness.
        _ => return Err(Error::internal()),
    };
    Ok(error)
}

use unifs_oauth_kit::Error as OauthError;
use unifs_provider_api::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveOperation {
    Stat,

    Download,

    Location,

    Delete,

    Session,

    Upload,

    UploadStart,

    Other,
}

#[must_use]
pub fn map_drive_error(status: u16, body: &str, operation: DriveOperation) -> Error {
    map_drive_error_with_retry(status, None, body, operation)
}

#[must_use]
pub fn map_drive_error_with_retry(
    status: u16,
    retry_after_ms: Option<u64>,
    body: &str,
    operation: DriveOperation,
) -> Error {
    match status {
        401 => Error::auth_expired(),
        403 => map_forbidden(body, retry_after_ms, operation),
        404 => map_not_found(operation),
        408 => Error::transient(),
        429 => Error::rate_limited(retry_after_ms),
        500..=599 => Error::transient(),
        _ => Error::internal(),
    }
}

pub(crate) fn retry_after_from(response: &reqwest::Response) -> Option<u64> {
    response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|text| text.trim().parse::<u64>().ok())
        .map(|seconds| seconds.saturating_mul(1000))
}

#[must_use]
pub fn map_network_error(_operation: DriveOperation) -> Error {
    Error::transient()
}

#[must_use]
pub fn map_token_exchange_error(body: &str) -> Error {
    match oauth_error_code(body).as_deref() {
        Some("invalid_grant") => Error::auth_expired(),
        _ => Error::transient(),
    }
}

fn map_forbidden(body: &str, retry_after_ms: Option<u64>, operation: DriveOperation) -> Error {
    if is_forbidden_reason(body) {
        return match operation {
            DriveOperation::Delete => Error::delete_not_found(),
            DriveOperation::Stat
            | DriveOperation::Download
            | DriveOperation::Location
            | DriveOperation::Session => map_not_found(operation),
            DriveOperation::Upload | DriveOperation::UploadStart | DriveOperation::Other => {
                Error::internal()
            }
        };
    }
    match drive_reason(body).as_deref() {
        Some("userRateLimitExceeded" | "rateLimitExceeded") => Error::rate_limited(retry_after_ms),
        Some("storageQuotaExceeded") => Error::quota_exceeded(None),
        Some("dailyLimitExceeded") => Error::daily_limit(Some(
            retry_after_ms.unwrap_or(crate::rate_limit::ESCALATED_RETRY_AFTER_MS),
        )),
        Some("teamDriveFileLimitExceeded") => Error::quota_exceeded(None),
        _ => Error::internal(),
    }
}

fn map_not_found(operation: DriveOperation) -> Error {
    match operation {
        DriveOperation::Stat => Error::stat_not_found(),
        DriveOperation::Download => Error::download_not_found(),
        DriveOperation::Location | DriveOperation::UploadStart => Error::location_not_found(),
        DriveOperation::Delete => Error::delete_not_found(),
        DriveOperation::Session => Error::upload_session_missing(),
        DriveOperation::Upload | DriveOperation::Other => Error::internal(),
    }
}

pub(crate) fn is_forbidden_reason(body: &str) -> bool {
    matches!(drive_reason(body).as_deref(), Some("insufficientPermissions" | "forbidden"))
}

pub(crate) fn is_rate_limit_reason(body: &str) -> bool {
    matches!(drive_reason(body).as_deref(), Some("userRateLimitExceeded" | "rateLimitExceeded"))
}

pub(crate) fn drive_reason(body: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    value.pointer("/error/errors/0/reason").and_then(serde_json::Value::as_str).map(str::to_owned)
}

fn oauth_error_code(body: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    value.get("error").and_then(serde_json::Value::as_str).map(str::to_owned)
}

#[must_use]
pub fn map_oauth_error(error: &OauthError) -> Error {
    match error.code() {
        "oauth.wait.timeout" | "oauth.wait.cancelled" | "oauth.redirect.denied" => {
            Error::cancelled()
        }
        "oauth.browser.failed" => Error::authorize_browser_failed(),
        "oauth.listener.bind_failed" | "oauth.listener.io_failed" => Error::transient(),
        "oauth.redirect.path_invalid" => Error::authorize_url_invalid(),
        _ => Error::internal(),
    }
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::fs;

use unifs_oauth_kit::{Error as OauthError, ErrorDetail};
use unifs_provider_api::{error_kind_of, ErrorKind};
use unifs_provider_gdrive::{
    map_drive_error, map_drive_error_with_retry, map_network_error, map_oauth_error,
    map_token_exchange_error, DriveOperation, ESCALATED_RETRY_AFTER_MS,
};

fn operation_of(text: &str) -> DriveOperation {
    match text {
        "stat" => DriveOperation::Stat,
        "download" => DriveOperation::Download,
        "location" => DriveOperation::Location,
        "delete" => DriveOperation::Delete,
        "session" => DriveOperation::Session,
        "upload" => DriveOperation::Upload,
        "uploadstart" => DriveOperation::UploadStart,
        "other" => DriveOperation::Other,
        other => panic!("unknown operation {other}"),
    }
}

fn kind_of(text: &str) -> ErrorKind {
    match text {
        "Transient" => ErrorKind::Transient,
        "RateLimited" => ErrorKind::RateLimited,
        "AuthExpired" => ErrorKind::AuthExpired,
        "QuotaExceeded" => ErrorKind::QuotaExceeded,
        "NotFound" => ErrorKind::NotFound,
        "Integrity" => ErrorKind::Integrity,
        "Conflict" => ErrorKind::Conflict,
        "UserActionRequired" => ErrorKind::UserActionRequired,
        "Bug" => ErrorKind::Bug,
        other => panic!("unknown kind {other}"),
    }
}

fn drive_body(reason: &str) -> String {
    if reason.is_empty() {
        String::new()
    } else {
        format!(
            "{{\"error\":{{\"code\":403,\"message\":\"provider text {reason}\",\"errors\":[{{\"reason\":\"{reason}\",\"message\":\"provider text\"}}]}}}}"
        )
    }
}

#[test]
fn every_error_row_maps_to_its_catalog_code_and_kind() {
    let text =
        fs::read_to_string("tests/fixtures/drive_error_rows.txt").expect("the fixture must exist");
    let mut rows = 0;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split('|').collect();
        let [status_text, reason, operation_text, expected_code, expected_kind] = parts.as_slice()
        else {
            panic!("fixture row shape: {line}");
        };
        let operation = operation_of(operation_text);
        let error = if *status_text == "network" {
            map_network_error(operation)
        } else {
            let status = status_text.parse::<u16>().expect("status is numeric");
            map_drive_error(status, &drive_body(reason), operation)
        };
        assert_eq!(error.code(), *expected_code, "row: {line}");
        assert_eq!(error_kind_of(&error), kind_of(expected_kind), "row: {line}");
        rows += 1;
    }
    assert_eq!(rows, 32);
}

#[test]
fn a_rate_limited_response_keeps_the_server_retry_after() {
    let error = map_drive_error_with_retry(429, Some(1500), "", DriveOperation::Upload);
    assert_eq!(error.code(), "provider.rate_limited");
    assert_eq!(unifs_provider_api::retry_after_ms(&error), Some(1500));
}

#[test]
fn a_forbidden_delete_is_reported_as_missing() {
    let error =
        map_drive_error(403, &drive_body("insufficientPermissions"), DriveOperation::Delete);
    assert_eq!(error.code(), "provider.delete.not_found");
    assert_eq!(error_kind_of(&error), ErrorKind::NotFound);
}

#[test]
fn quota_and_rate_limit_mapping_carries_no_retry_after() {
    let rate = map_drive_error(403, &drive_body("userRateLimitExceeded"), DriveOperation::Upload);
    assert_eq!(rate.code(), "provider.rate_limited");
    assert_eq!(unifs_provider_api::retry_after_ms(&rate), None);

    let quota = map_drive_error(403, &drive_body("storageQuotaExceeded"), DriveOperation::Upload);
    assert_eq!(quota.code(), "provider.quota_exceeded");
    assert_eq!(unifs_provider_api::retry_after_ms(&quota), None);
}

#[test]
fn storage_quota_ignores_retry_after_while_rate_limits_keep_it() {
    let quota = map_drive_error_with_retry(
        403,
        Some(2_500),
        &drive_body("storageQuotaExceeded"),
        DriveOperation::Upload,
    );
    assert_eq!(quota.code(), "provider.quota_exceeded");
    assert_eq!(unifs_provider_api::retry_after_ms(&quota), None);

    let rate = map_drive_error_with_retry(
        403,
        Some(2_500),
        &drive_body("userRateLimitExceeded"),
        DriveOperation::Upload,
    );
    assert_eq!(rate.code(), "provider.rate_limited");
    assert_eq!(unifs_provider_api::retry_after_ms(&rate), Some(2_500));

    let daily = map_drive_error_with_retry(429, Some(2_500), "", DriveOperation::Other);
    assert_eq!(daily.code(), "provider.rate_limited");
    assert_eq!(unifs_provider_api::retry_after_ms(&daily), Some(2_500));
}

#[test]
fn drive_daily_limit_maps_to_daily_limit_with_a_long_retry_after() {
    let error = map_drive_error(403, &drive_body("dailyLimitExceeded"), DriveOperation::Upload);
    assert_eq!(error.code(), "provider.daily_limit");
    assert_eq!(unifs_provider_api::retry_after_ms(&error), Some(ESCALATED_RETRY_AFTER_MS));
}

#[test]
fn a_team_drive_file_limit_is_a_non_retryable_quota() {
    let error =
        map_drive_error(403, &drive_body("teamDriveFileLimitExceeded"), DriveOperation::Upload);
    assert_eq!(error.code(), "provider.quota_exceeded");
    assert_eq!(unifs_provider_api::retry_after_ms(&error), None);
}

#[test]
fn token_exchange_errors_map_invalid_grant_to_auth_expired() {
    let expired = map_token_exchange_error(r#"{"error":"invalid_grant"}"#);
    assert_eq!(expired.code(), "provider.auth.expired");
    assert_eq!(error_kind_of(&expired), ErrorKind::AuthExpired);

    let other = map_token_exchange_error(r#"{"error":"invalid_client"}"#);
    assert_eq!(other.code(), "provider.transient");
    assert_eq!(error_kind_of(&other), ErrorKind::Transient);

    let unreadable = map_token_exchange_error("not json");
    assert_eq!(unreadable.code(), "provider.transient");
}

#[test]
fn http_401_is_auth_expired_before_any_refresh_decision() {
    let error = map_drive_error(401, "", DriveOperation::Stat);
    assert_eq!(error.code(), "provider.auth.expired");
    assert_eq!(error_kind_of(&error), ErrorKind::AuthExpired);
}

#[test]
fn oauth_kit_codes_map_to_the_provider_catalog() {
    let cases = [
        (OauthError::wait_timeout(), "provider.cancelled"),
        (OauthError::wait_cancelled(), "provider.cancelled"),
        (OauthError::redirect_denied(), "provider.cancelled"),
        (OauthError::state_mismatch(), "provider.internal"),
        (OauthError::redirect_malformed(), "provider.internal"),
        (OauthError::browser_failed(), "provider.authorize.browser_failed"),
        (OauthError::listener_bind_failed(), "provider.transient"),
        (OauthError::listener_io_failed(), "provider.transient"),
        (OauthError::redirect_path_invalid(0), "provider.authorize.url_invalid"),
        (OauthError::pkce_verifier_invalid(ErrorDetail::Length, 1), "provider.internal"),
    ];
    for (error, expected) in cases {
        let mapped = map_oauth_error(&error);
        assert_eq!(mapped.code(), expected, "oauth code {}", error.code());
    }
}

#[test]
fn rendered_errors_contain_no_provider_text_or_secret() {
    let body = r#"{"error":{"errors":[{"reason":"domainPolicy","message":"leaked refresh-token-1234 https://secret.example/code=abc"}]}}"#;
    let errors = [
        map_drive_error(403, body, DriveOperation::Other),
        map_drive_error(404, "", DriveOperation::Stat),
        map_drive_error(500, body, DriveOperation::Upload),
        map_network_error(DriveOperation::Download),
        map_token_exchange_error(r#"{"error":"invalid_grant"}"#),
    ];
    for error in errors {
        let rendered = format!("{error} {error:?}");
        assert!(!rendered.contains("refresh-token-1234"), "{rendered}");
        assert!(!rendered.contains("secret.example"), "{rendered}");
        assert!(!rendered.contains("code=abc"), "{rendered}");
        assert!(!rendered.contains("domainPolicy"), "{rendered}");
    }
}

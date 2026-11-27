#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::fs;
use std::sync::Arc;

use serde_json::json;
use unifs_provider_api::{
    retry_after_ms, CancelFlag, MimeType, ObjectName, ProviderFactory, ProviderObjectId,
};
use unifs_provider_gdrive::{
    record_upload_success, should_escalate_rate_limit, CredentialBlob, GDriveConfig, GDriveFactory,
    UploadRateLimitState, ESCALATED_RETRY_AFTER_MS, ESCALATION_MIN_CONSECUTIVE_UPLOADS,
    ESCALATION_MIN_STREAK_MS, GDRIVE_PIECE_ALIGNMENT,
};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const NOW: i64 = 1_800_000_000_000;

#[test]
fn escalation_fixture_rows() {
    let text =
        fs::read_to_string("tests/fixtures/escalation_rows.txt").expect("the fixture must exist");
    let mut rows = 0;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split('|').collect();
        let [prior, elapsed, expected] = parts.as_slice() else {
            panic!("fixture row shape: {line}");
        };
        let prior: u32 = prior.parse().expect("prior is numeric");
        let elapsed: i64 = elapsed.parse().expect("elapsed is numeric");
        let expected: bool = expected.parse().expect("expected is boolean");
        let now = NOW;
        let start = now - elapsed;
        let mut state = UploadRateLimitState::default();
        for _ in 0..prior {
            record_upload_observation(&mut state, start);
        }
        let escalated = record_upload_observation(&mut state, now);
        assert_eq!(escalated, expected, "row: {line}");
        assert_eq!(state.consecutive_uploads(), prior + 1, "row: {line}");
        rows += 1;
    }
    assert_eq!(rows, 7);
}

fn record_upload_observation(state: &mut UploadRateLimitState, now_ms: i64) -> bool {
    state.observe_rate_limited_upload(now_ms)
}

#[test]
fn thresholds_are_exact() {
    let mut state = UploadRateLimitState::default();
    for index in 1..=ESCALATION_MIN_CONSECUTIVE_UPLOADS {
        let escalated = state.observe_rate_limited_upload(NOW);
        assert!(!escalated, "observation {index} is below the duration");
    }
    assert_eq!(state.consecutive_uploads(), ESCALATION_MIN_CONSECUTIVE_UPLOADS);
    assert_eq!(state.streak_start_ms(), Some(NOW));
    assert!(!should_escalate_rate_limit(&state, NOW + ESCALATION_MIN_STREAK_MS - 1));
    assert!(should_escalate_rate_limit(&state, NOW + ESCALATION_MIN_STREAK_MS));
}

#[test]
fn a_successful_upload_resets_the_counter_and_streak() {
    let mut state = UploadRateLimitState::default();
    for _ in 0..5 {
        state.observe_rate_limited_upload(NOW);
    }
    assert!(state.observe_rate_limited_upload(NOW + ESCALATION_MIN_STREAK_MS));
    record_upload_success(&mut state);
    assert_eq!(state.consecutive_uploads(), 0);
    assert!(!should_escalate_rate_limit(&state, NOW + ESCALATION_MIN_STREAK_MS));
    assert!(!state.observe_rate_limited_upload(NOW + ESCALATION_MIN_STREAK_MS));
}

#[test]
fn escalation_repeats_while_the_counter_and_streak_survive() {
    let mut state = UploadRateLimitState::default();
    for _ in 0..ESCALATION_MIN_CONSECUTIVE_UPLOADS {
        state.observe_rate_limited_upload(NOW);
    }
    assert!(state.observe_rate_limited_upload(NOW + ESCALATION_MIN_STREAK_MS));
    assert!(state.observe_rate_limited_upload(NOW + ESCALATION_MIN_STREAK_MS + 3_600_000));
}

#[tokio::test]
async fn persistent_rate_limited_uploads_escalate_to_quota_exceeded() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "access-token-1",
            "expires_in": 3600
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/upload/drive/v3/files"))
        .and(query_param("uploadType", "resumable"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Location", format!("{}/upload-session/cap", server.uri())),
        )
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/upload-session/cap"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({
            "error": { "errors": [{ "reason": "userRateLimitExceeded" }] }
        })))
        .up_to_n_times(4)
        .mount(&server)
        .await;

    let mut config = GDriveConfig::new("test-client-id", "test-client-secret");
    config.api_base_url = server.uri();
    config.token_base_url = server.uri();
    config.consent_base_url = server.uri();
    let clock = Arc::new(common::TestClock::new(NOW));
    let factory =
        GDriveFactory::new(config, reqwest::Client::new(), clock.clone(), common::fixed_rng(59));
    let blob = CredentialBlob::encode_refresh_token("refresh-token-1").expect("the blob encodes");
    let provider = factory.restore(blob.bytes()).expect("the provider restores");
    let location = ProviderObjectId::new("loc-id".to_owned()).expect("id");
    let name = ObjectName::from_bytes(b"part-1").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session = provider
        .begin_upload(&location, &name, GDRIVE_PIECE_ALIGNMENT, &mime)
        .await
        .expect("begin succeeds");
    let piece = vec![0_u8; GDRIVE_PIECE_ALIGNMENT as usize];

    let first = session.send_piece(0, &piece, &CancelFlag::new()).await;
    assert_eq!(error_code(first), "provider.rate_limited");
    clock.advance(600_000);
    let second = session.send_piece(0, &piece, &CancelFlag::new()).await;
    assert_eq!(error_code(second), "provider.rate_limited");
    clock.advance(1_260_000);
    let third = session.send_piece(0, &piece, &CancelFlag::new()).await;
    let error = third.expect_err("the third rate limit escalates");
    assert_eq!(error.code(), "provider.quota_exceeded");
    assert_eq!(retry_after_ms(&error), Some(ESCALATED_RETRY_AFTER_MS));

    clock.advance(3_600_000);
    let fourth = session.send_piece(0, &piece, &CancelFlag::new()).await;
    let error = fourth.expect_err("the cap is still hit");
    assert_eq!(error.code(), "provider.quota_exceeded");
    assert_eq!(retry_after_ms(&error), Some(ESCALATED_RETRY_AFTER_MS));
}

fn error_code(result: Result<u64, unifs_provider_api::Error>) -> &'static str {
    match result {
        Ok(_) => "ok",
        Err(error) => error.code(),
    }
}

#[test]
fn accounts_keep_independent_counters() {
    let mut left = UploadRateLimitState::default();
    let mut right = UploadRateLimitState::default();
    for _ in 0..ESCALATION_MIN_CONSECUTIVE_UPLOADS {
        left.observe_rate_limited_upload(NOW);
    }
    assert!(left.observe_rate_limited_upload(NOW + ESCALATION_MIN_STREAK_MS));
    assert_eq!(right.consecutive_uploads(), 0);
    assert!(!right.observe_rate_limited_upload(NOW + ESCALATION_MIN_STREAK_MS));
}

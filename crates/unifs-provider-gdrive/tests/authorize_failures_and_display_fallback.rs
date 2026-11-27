#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::fs;
use std::sync::Arc;

use serde_json::json;
use unifs_provider_api::{ErrorKind, ProviderFactory};
use unifs_provider_gdrive::{GDriveConfig, GDriveFactory};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn factory(config: GDriveConfig) -> GDriveFactory {
    GDriveFactory::new(
        config,
        reqwest::Client::new(),
        Arc::new(common::stepped_clock()),
        common::fixed_rng(13),
    )
}

async fn mount_token(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "access-token-1",
            "refresh_token": "refresh-token-1",
            "expires_in": 3600
        })))
        .mount(server)
        .await;
}

async fn mount_about(server: &MockServer, user: serde_json::Value) {
    Mock::given(method("GET"))
        .and(path("/drive/v3/about"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "user": user })))
        .mount(server)
        .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn user_denial_returns_cancelled() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    let clock = Arc::new(common::stepped_clock());
    let host = common::RecordingHost::with_denial(clock);
    let error = match factory(common::config(&server.uri())).authorize(&host).await {
        Ok(_) => panic!("denial must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.cancelled");
    assert_eq!(unifs_provider_api::error_kind_of(&error), ErrorKind::UserActionRequired);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn consent_timeout_returns_cancelled() {
    let server = MockServer::start().await;
    let clock = Arc::new(common::stepped_clock());
    let host = common::RecordingHost::new(clock);
    let config = common::config_with_consent_timeout(&server.uri(), 1_000);
    let error = match factory(config).authorize(&host).await {
        Ok(_) => panic!("timeout must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.cancelled");
    assert_eq!(unifs_provider_api::error_kind_of(&error), ErrorKind::UserActionRequired);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn browser_failure_returns_authorize_browser_failed() {
    let server = MockServer::start().await;
    let clock = Arc::new(common::stepped_clock());
    let host = common::FailingHost::new(clock);
    let error = match factory(common::config(&server.uri())).authorize(&host).await {
        Ok(_) => panic!("browser failure must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.authorize.browser_failed");
    assert_eq!(unifs_provider_api::error_kind_of(&error), ErrorKind::UserActionRequired);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invalid_grant_returns_auth_expired() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({ "error": "invalid_grant" })))
        .mount(&server)
        .await;
    let clock = Arc::new(common::stepped_clock());
    let host = common::RecordingHost::with_callback(clock, "stale-code");
    let error = match factory(common::config(&server.uri())).authorize(&host).await {
        Ok(_) => panic!("invalid_grant must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.auth.expired");
    assert_eq!(unifs_provider_api::error_kind_of(&error), ErrorKind::AuthExpired);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn network_failure_during_token_exchange_returns_transient() {
    let server = MockServer::start().await;
    let mut config = common::config(&server.uri());
    config.token_base_url = "http://127.0.0.1:1".to_owned();
    let clock = Arc::new(common::stepped_clock());
    let host = common::RecordingHost::with_callback(clock, "test-code");
    let error = match factory(config).authorize(&host).await {
        Ok(_) => panic!("network failure must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.transient");
    assert_eq!(unifs_provider_api::error_kind_of(&error), ErrorKind::Transient);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn display_identifier_follows_the_fixture_fallback_chain() {
    let text =
        fs::read_to_string("tests/fixtures/display_id_rows.txt").expect("the fixture must exist");
    let mut rows = 0;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (user_text, expected) = line.split_once('|').expect("fixture rows are pipe-separated");
        let user: serde_json::Value =
            serde_json::from_str(user_text).expect("fixture user JSON parses");
        let server = MockServer::start().await;
        mount_token(&server).await;
        mount_about(&server, user).await;
        let clock = Arc::new(common::stepped_clock());
        let host = common::RecordingHost::with_callback(clock, "test-code");
        let result = factory(common::config(&server.uri())).authorize(&host).await;
        if expected == "provider.internal" {
            match result {
                Ok(_) => panic!("authorize must fail: {line}"),
                Err(error) => assert_eq!(error.code(), expected, "row: {line}"),
            }
        } else {
            let account = result.expect("authorize succeeds");
            assert_eq!(account.display_identifier.as_str(), expected, "row: {line}");
        }
        rows += 1;
    }
    assert_eq!(rows, 5);
}

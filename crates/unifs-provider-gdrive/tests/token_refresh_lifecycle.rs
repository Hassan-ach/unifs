#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::sync::Arc;

use serde_json::json;
use unifs_provider_api::{ErrorKind, ProviderFactory};
use unifs_provider_gdrive::{CredentialBlob, GDriveConfig, GDriveFactory};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const START_MS: i64 = 1_700_000_000_000;

fn factory(config: GDriveConfig, clock: Arc<common::TestClock>) -> GDriveFactory {
    GDriveFactory::new(config, reqwest::Client::new(), clock, common::fixed_rng(17))
}

fn restored(
    config: &GDriveConfig,
    clock: Arc<common::TestClock>,
) -> Box<dyn unifs_provider_api::StorageProvider> {
    let blob = CredentialBlob::encode_refresh_token("refresh-token-1").expect("the blob encodes");
    factory(config.clone(), clock).restore(blob.bytes()).expect("the provider restores")
}

fn about_body() -> serde_json::Value {
    json!({
        "user": { "emailAddress": "user@example.com" },
        "storageQuota": { "limit": "1000", "usage": "100" }
    })
}

async fn mount_token_once(server: &MockServer, access_token: &str) {
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": access_token,
            "expires_in": 3600,
            "token_type": "Bearer"
        })))
        .up_to_n_times(1)
        .mount(server)
        .await;
}

async fn token_request_count(server: &MockServer) -> usize {
    server
        .received_requests()
        .await
        .expect("requests are recorded")
        .iter()
        .filter(|request| request.url.path() == "/token")
        .count()
}

async fn about_request_count(server: &MockServer) -> usize {
    server
        .received_requests()
        .await
        .expect("requests are recorded")
        .iter()
        .filter(|request| request.url.path() == "/drive/v3/about")
        .count()
}

#[tokio::test]
async fn a_rotated_refresh_token_is_reported_to_the_updater() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "access-token-1",
            "refresh_token": "rotated-refresh-token-2",
            "expires_in": 3600,
            "token_type": "Bearer"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/about"))
        .respond_with(ResponseTemplate::new(200).set_body_json(about_body()))
        .mount(&server)
        .await;

    let clock = Arc::new(common::TestClock::new(START_MS));
    let captured: Arc<std::sync::Mutex<Vec<Vec<u8>>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
    let update: Arc<dyn unifs_provider_api::CredentialUpdate> = {
        let captured = Arc::clone(&captured);
        Arc::new(move |credentials: &[u8]| {
            if let Ok(mut captured) = captured.lock() {
                captured.push(credentials.to_vec());
            }
            Ok(())
        })
    };
    let blob = CredentialBlob::encode_refresh_token("refresh-token-1").expect("the blob encodes");
    let provider = factory(common::config(&server.uri()), clock)
        .restore_with_credential_update(blob.bytes(), Some(update))
        .expect("the provider restores");
    provider.account_info().await.expect("the refresh succeeds");

    let updates = captured.lock().expect("the updates are readable");
    assert_eq!(updates.len(), 1);
    let rotated = CredentialBlob::decode(&updates[0]).expect("the updated blob decodes");
    assert_eq!(rotated.refresh_token(), "rotated-refresh-token-2");
}

#[tokio::test]
async fn a_retry_after_header_reaches_the_provider_error() {
    let server = MockServer::start().await;
    mount_token_once(&server, "access-token-1").await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/about"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "2").set_body_json(
            json!({
                "error": { "errors": [{ "reason": "rateLimitExceeded" }] }
            }),
        ))
        .mount(&server)
        .await;
    let provider =
        restored(&common::config(&server.uri()), Arc::new(common::TestClock::new(START_MS)));
    let error = provider.account_info().await.expect_err("rate limited");
    assert_eq!(error.code(), "provider.rate_limited");
    assert_eq!(unifs_provider_api::retry_after_ms(&error), Some(2_000));
}

#[tokio::test]
async fn a_failed_credential_persist_fails_the_refresh() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "access-token-1",
            "refresh_token": "rotated-refresh-token-2",
            "expires_in": 3600,
            "token_type": "Bearer"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/about"))
        .respond_with(ResponseTemplate::new(200).set_body_json(about_body()))
        .mount(&server)
        .await;

    let update: Arc<dyn unifs_provider_api::CredentialUpdate> =
        Arc::new(|_: &[u8]| Err(unifs_provider_api::Error::transient()));
    let blob = CredentialBlob::encode_refresh_token("refresh-token-1").expect("the blob encodes");
    let provider =
        factory(common::config(&server.uri()), Arc::new(common::TestClock::new(START_MS)))
            .restore_with_credential_update(blob.bytes(), Some(update))
            .expect("the provider restores");
    let error = provider.account_info().await.expect_err("the refresh must fail");
    assert_eq!(error.code(), "provider.transient");
}

#[tokio::test]
async fn proactive_refresh_replaces_the_token_sixty_seconds_before_expiry() {
    let server = MockServer::start().await;
    mount_token_once(&server, "access-token-1").await;
    mount_token_once(&server, "access-token-2").await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/about"))
        .respond_with(ResponseTemplate::new(200).set_body_json(about_body()))
        .mount(&server)
        .await;

    let clock = Arc::new(common::TestClock::new(START_MS));
    let provider = restored(&common::config(&server.uri()), Arc::clone(&clock));

    provider.account_info().await.expect("the first read uses the refreshed token");
    assert_eq!(token_request_count(&server).await, 1);

    provider.account_info().await.expect("the cached token is reused");
    assert_eq!(token_request_count(&server).await, 1);

    clock.advance(3_600_000 - 30_000);
    provider.account_info().await.expect("the token refreshes before expiry");
    assert_eq!(token_request_count(&server).await, 2);

    let requests = server.received_requests().await.expect("requests are recorded");
    let authorizations: Vec<String> = requests
        .iter()
        .filter(|request| request.url.path() == "/drive/v3/about")
        .filter_map(|request| request.headers.get("authorization"))
        .map(|value| value.to_str().expect("the header is text").to_owned())
        .collect();
    assert_eq!(
        authorizations,
        vec!["Bearer access-token-1", "Bearer access-token-1", "Bearer access-token-2"]
    );
}

#[tokio::test]
async fn a_401_refreshes_once_and_retries_the_call_once() {
    let server = MockServer::start().await;
    mount_token_once(&server, "access-token-1").await;
    mount_token_once(&server, "access-token-2").await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/about"))
        .and(header("authorization", "Bearer access-token-1"))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({
            "error": { "errors": [{ "reason": "authError" }] }
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/about"))
        .respond_with(ResponseTemplate::new(200).set_body_json(about_body()))
        .mount(&server)
        .await;

    let clock = Arc::new(common::TestClock::new(START_MS));
    let provider = restored(&common::config(&server.uri()), clock);
    provider.account_info().await.expect("the retried call succeeds");

    assert_eq!(token_request_count(&server).await, 2);
    assert_eq!(about_request_count(&server).await, 2);
}

#[tokio::test]
async fn concurrent_calls_wait_for_one_refresh_result() {
    let server = MockServer::start().await;
    mount_token_once(&server, "access-token-1").await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/about"))
        .respond_with(ResponseTemplate::new(200).set_body_json(about_body()))
        .mount(&server)
        .await;

    let clock = Arc::new(common::TestClock::new(START_MS));
    let provider = restored(&common::config(&server.uri()), clock);
    let (left, right) = tokio::join!(provider.account_info(), provider.account_info());
    left.expect("the first call succeeds");
    right.expect("the second call succeeds");

    assert_eq!(token_request_count(&server).await, 1);
}

#[tokio::test]
async fn refresh_with_invalid_grant_returns_auth_expired() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({ "error": "invalid_grant" })))
        .mount(&server)
        .await;

    let clock = Arc::new(common::TestClock::new(START_MS));
    let provider = restored(&common::config(&server.uri()), clock);
    let error = match provider.account_info().await {
        Ok(_) => panic!("invalid_grant must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.auth.expired");
    assert_eq!(unifs_provider_api::error_kind_of(&error), ErrorKind::AuthExpired);
}

#[tokio::test]
async fn refresh_network_failure_returns_transient() {
    let server = MockServer::start().await;
    let mut config = common::config(&server.uri());
    config.token_base_url = "http://127.0.0.1:1".to_owned();
    let clock = Arc::new(common::TestClock::new(START_MS));
    let provider = restored(&config, clock);
    let error = match provider.account_info().await {
        Ok(_) => panic!("network failure must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.transient");
    assert_eq!(unifs_provider_api::error_kind_of(&error), ErrorKind::Transient);
}

#[tokio::test]
async fn a_retry_that_still_returns_401_is_auth_expired() {
    let server = MockServer::start().await;
    mount_token_once(&server, "access-token-1").await;
    mount_token_once(&server, "access-token-2").await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/about"))
        .respond_with(
            ResponseTemplate::new(401)
                .set_body_json(json!({ "error": { "errors": [{ "reason": "authError" }] } })),
        )
        .mount(&server)
        .await;

    let clock = Arc::new(common::TestClock::new(START_MS));
    let provider = restored(&common::config(&server.uri()), clock);
    let error = match provider.account_info().await {
        Ok(_) => panic!("a repeated 401 must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.auth.expired");
    assert_eq!(token_request_count(&server).await, 2);
    assert_eq!(about_request_count(&server).await, 2);
}

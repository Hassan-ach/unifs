#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::sync::Arc;

use serde_json::json;
use unifs_provider_api::{ErrorKind, ProviderFactory, StorageProvider};
use unifs_provider_gdrive::{CredentialBlob, GDriveConfig, GDriveFactory};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const NOW: i64 = 1_700_000_000_000;

fn restored(server: &MockServer) -> Box<dyn StorageProvider> {
    let mut config = GDriveConfig::new("test-client-id", "test-client-secret");
    config.api_base_url = server.uri();
    config.token_base_url = server.uri();
    config.consent_base_url = server.uri();
    let factory = GDriveFactory::new(
        config,
        reqwest::Client::new(),
        Arc::new(common::TestClock::new(NOW)),
        common::fixed_rng(53),
    );
    let blob = CredentialBlob::encode_refresh_token("refresh-token-1").expect("the blob encodes");
    factory.restore(blob.bytes()).expect("the provider restores")
}

#[tokio::test]
async fn revoke_posts_the_refresh_token_and_succeeds_twice() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/revoke"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    let provider = restored(&server);
    provider.revoke().await.expect("the first revoke succeeds");
    provider.revoke().await.expect("the second revoke succeeds");

    let requests = server.received_requests().await.expect("requests are recorded");
    let revokes: Vec<&wiremock::Request> =
        requests.iter().filter(|request| request.url.path() == "/revoke").collect();
    assert_eq!(revokes.len(), 1, "a second revoke makes no new call");
    let form = std::str::from_utf8(&revokes[0].body).expect("the form is UTF-8");
    assert!(form.contains("token=refresh-token-1"));
    assert!(requests.iter().all(|request| request.method != "DELETE"));
}

#[tokio::test]
async fn every_operation_after_revoke_is_auth_expired() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/revoke"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    let provider = restored(&server);
    provider.revoke().await.expect("revoke succeeds");
    let error = match provider.capabilities() {
        Ok(_) => panic!("a revoked provider must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.auth.expired");
    assert_eq!(unifs_provider_api::error_kind_of(&error), ErrorKind::AuthExpired);
}

#[tokio::test]
async fn revocation_rate_limit_and_server_failure_map_to_catalog_codes() {
    let cases = [
        (429, "provider.rate_limited", ErrorKind::RateLimited),
        (500, "provider.transient", ErrorKind::Transient),
    ];
    for (status, code, kind) in cases {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/revoke"))
            .respond_with(ResponseTemplate::new(status).set_body_json(json!({
                "error": "provider text"
            })))
            .mount(&server)
            .await;
        let provider = restored(&server);
        let error = match provider.revoke().await {
            Ok(_) => panic!("status {status} must fail"),
            Err(error) => error,
        };
        assert_eq!(error.code(), code);
        assert_eq!(unifs_provider_api::error_kind_of(&error), kind);
    }
}

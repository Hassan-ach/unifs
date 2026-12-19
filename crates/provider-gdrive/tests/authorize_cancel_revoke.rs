#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::sync::Arc;

use provider_api::{AuthHost, CancelFlag, ErrorKind, ProviderFactory};
use provider_gdrive::GDriveFactory;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Respond, ResponseTemplate};

struct CancelAfter {
    cancel: CancelFlag,
    body: serde_json::Value,
}

impl Respond for CancelAfter {
    fn respond(&self, _request: &wiremock::Request) -> ResponseTemplate {
        self.cancel.set();
        ResponseTemplate::new(200).set_body_json(self.body.clone())
    }
}

fn factory(server: &MockServer) -> GDriveFactory {
    GDriveFactory::new(
        common::config(&server.uri()),
        reqwest::Client::new(),
        Arc::new(common::stepped_clock()),
        common::fixed_rng(19),
    )
}

fn token_body() -> serde_json::Value {
    json!({
        "access_token": "access-token-1",
        "refresh_token": "refresh-token-1",
        "expires_in": 3600
    })
}

async fn mount_token(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(token_body()))
        .mount(server)
        .await;
}

async fn mount_revoke(server: &MockServer, status: u16) {
    Mock::given(method("POST"))
        .and(path("/revoke"))
        .respond_with(ResponseTemplate::new(status))
        .mount(server)
        .await;
}

async fn revoke_requests(server: &MockServer) -> Vec<wiremock::Request> {
    server
        .received_requests()
        .await
        .expect("requests are recorded")
        .into_iter()
        .filter(|request| request.url.path() == "/revoke")
        .collect()
}

async fn expect_cancelled(server: &MockServer, host: &common::RecordingHost) {
    let error = match factory(server).authorize(host).await {
        Ok(_) => panic!("a cancelled authorization must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.cancelled");
    assert_eq!(provider_api::error_kind_of(&error), ErrorKind::UserActionRequired);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancel_after_the_code_exchange_revokes_the_grant() {
    let server = MockServer::start().await;
    let clock = Arc::new(common::stepped_clock());
    let host = common::RecordingHost::with_callback(clock, "test-auth-code");
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(CancelAfter { cancel: host.cancel_flag().clone(), body: token_body() })
        .mount(&server)
        .await;
    mount_revoke(&server, 200).await;

    expect_cancelled(&server, &host).await;

    let revokes = revoke_requests(&server).await;
    assert_eq!(revokes.len(), 1, "the grant is revoked exactly once");
    let form = std::str::from_utf8(&revokes[0].body).expect("the form is UTF-8");
    assert!(form.contains("token=refresh-token-1"));
    assert!(!form.contains("access-token-1"), "the access token is not sent: {form}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancel_after_the_display_lookup_revokes_the_grant() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    let clock = Arc::new(common::stepped_clock());
    let host = common::RecordingHost::with_callback(clock, "test-auth-code");
    Mock::given(method("GET"))
        .and(path("/drive/v3/about"))
        .respond_with(CancelAfter {
            cancel: host.cancel_flag().clone(),
            body: json!({ "user": { "emailAddress": "user@example.com" } }),
        })
        .mount(&server)
        .await;
    mount_revoke(&server, 200).await;

    expect_cancelled(&server, &host).await;

    assert_eq!(revoke_requests(&server).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_revocation_still_returns_cancelled() {
    let server = MockServer::start().await;
    let clock = Arc::new(common::stepped_clock());
    let host = common::RecordingHost::with_callback(clock, "test-auth-code");
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(CancelAfter { cancel: host.cancel_flag().clone(), body: token_body() })
        .mount(&server)
        .await;
    mount_revoke(&server, 500).await;

    expect_cancelled(&server, &host).await;

    assert_eq!(revoke_requests(&server).await.len(), 1);
}

#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::sync::Arc;

use provider_api::{ErrorKind, ProviderFactory};
use provider_gdrive::{CredentialBlob, GDriveFactory};
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn factory(server: &MockServer) -> GDriveFactory {
    GDriveFactory::new(
        common::config(&server.uri()),
        reqwest::Client::new(),
        Arc::new(common::stepped_clock()),
        common::fixed_rng(11),
    )
}

async fn mount_token(server: &MockServer, with_refresh: bool) {
    let mut body = json!({
        "access_token": "access-token-1",
        "expires_in": 3600,
        "token_type": "Bearer"
    });
    if with_refresh {
        body["refresh_token"] = json!("refresh-token-1");
    }
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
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
async fn full_installed_app_flow_returns_a_connected_account() {
    let server = MockServer::start().await;
    mount_token(&server, true).await;
    mount_about(&server, json!({ "emailAddress": "user@example.com" })).await;

    let clock = Arc::new(common::stepped_clock());
    let host = common::RecordingHost::with_callback(clock, "test-auth-code");
    let account = factory(&server).authorize(&host).await.expect("authorize succeeds");

    assert_eq!(account.display_identifier.as_str(), "user@example.com");
    let blob = CredentialBlob::decode(account.credentials.bytes()).expect("the blob decodes");
    assert_eq!(blob.refresh_token(), "refresh-token-1");
    assert!(account.provider.capabilities().expect("the provider works").range_reads);

    let opened = host.opened();
    assert_eq!(opened.len(), 1);
    let url = url::Url::parse(&opened[0]).expect("the authorization URL parses");
    let pairs: std::collections::HashMap<String, String> =
        url.query_pairs().map(|(name, value)| (name.into_owned(), value.into_owned())).collect();
    assert_eq!(
        pairs.get("scope").map(String::as_str),
        Some("https://www.googleapis.com/auth/drive.file")
    );
    assert!(
        opened[0].contains("scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fdrive.file"),
        "the authorization URL contains the URL-encoded scope: {}",
        opened[0]
    );
    assert_eq!(pairs.get("access_type").map(String::as_str), Some("offline"));
    assert_eq!(pairs.get("prompt").map(String::as_str), Some("consent"));
    assert_eq!(pairs.get("response_type").map(String::as_str), Some("code"));
    assert_eq!(pairs.get("code_challenge_method").map(String::as_str), Some("S256"));
    assert_eq!(pairs.get("client_id").map(String::as_str), Some("test-client-id"));
    assert!(pairs.contains_key("state"));
    assert!(pairs.contains_key("code_challenge"));
    let redirect = pairs.get("redirect_uri").expect("a redirect URI is present");
    assert!(redirect.starts_with("http://127.0.0.1:"), "{redirect}");
    assert!(redirect.ends_with("/oauth/callback"), "{redirect}");

    let requests = server.received_requests().await.expect("requests are recorded");
    assert!(
        requests.iter().all(|request| request.url.path() != "/revoke"),
        "an uncancelled flow does not revoke the grant"
    );
    let token_request = requests
        .iter()
        .find(|request| request.url.path() == "/token")
        .expect("the token endpoint is called");
    let token_form = std::str::from_utf8(&token_request.body).expect("the form is UTF-8");
    assert!(token_form.contains("grant_type=authorization_code"));
    assert!(token_form.contains("code=test-auth-code"));
    assert!(token_form.contains("client_id=test-client-id"));
    assert!(token_form.contains("client_secret=test-client-secret"));
    assert!(token_form.contains("code_verifier="));
    assert!(token_form.contains("redirect_uri=http%3A%2F%2F127.0.0.1"));

    let about_request = requests
        .iter()
        .find(|request| request.url.path() == "/drive/v3/about")
        .expect("about.get is called");
    let authorization = about_request
        .headers
        .get("authorization")
        .expect("the bearer token is sent")
        .to_str()
        .expect("the header is text");
    assert_eq!(authorization, "Bearer access-token-1");
    let fields = about_request.url.query_pairs().find(|(name, _)| name == "fields");
    assert_eq!(
        fields.map(|(_, value)| value.into_owned()),
        Some("user(emailAddress,displayName,permissionId)".to_owned())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_token_response_without_a_refresh_token_is_internal() {
    let server = MockServer::start().await;
    mount_token(&server, false).await;

    let clock = Arc::new(common::stepped_clock());
    let host = common::RecordingHost::with_callback(clock, "test-auth-code");
    let error = match factory(&server).authorize(&host).await {
        Ok(_) => panic!("a missing refresh token must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.internal");
    assert_eq!(provider_api::error_kind_of(&error), ErrorKind::Bug);
}

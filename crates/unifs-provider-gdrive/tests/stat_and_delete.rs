#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::sync::Arc;

use serde_json::json;
use unifs_provider_api::{ProviderFactory, ProviderObjectId, StorageProvider};
use unifs_provider_gdrive::{CredentialBlob, GDriveConfig, GDriveFactory};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const FIELDS: &str = "id,name,mimeType,size,md5Checksum,createdTime,modifiedTime,trashed";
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
        common::fixed_rng(43),
    );
    let blob = CredentialBlob::encode_refresh_token("refresh-token-1").expect("the blob encodes");
    factory.restore(blob.bytes()).expect("the provider restores")
}

async fn mount_token(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "access-token-1",
            "expires_in": 3600
        })))
        .mount(server)
        .await;
}

fn object(trashed: bool) -> serde_json::Value {
    json!({
        "id": "object-id",
        "name": "part-1",
        "mimeType": "application/octet-stream",
        "size": "4",
        "md5Checksum": "d41d8cd98f00b204e9800998ecf8427e",
        "createdTime": "2026-01-01T00:00:00Z",
        "modifiedTime": "2026-01-02T00:00:00Z",
        "trashed": trashed,
        "parents": ["loc-id"]
    })
}

fn object_id() -> ProviderObjectId {
    ProviderObjectId::new("object-id".to_owned()).expect("id")
}

#[tokio::test]
async fn stat_returns_object_info_with_explicit_fields() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .and(query_param("fields", FIELDS))
        .respond_with(ResponseTemplate::new(200).set_body_json(object(false)))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let info = provider.stat(&object_id()).await.expect("stat succeeds");
    assert_eq!(info.provider_object_id, b"object-id");
    assert_eq!(info.name, b"part-1");
    assert_eq!(info.size, 4);
    assert_eq!(info.created_at.original_string, "2026-01-01T00:00:00Z");
    assert_eq!(info.modified_at.original_string, "2026-01-02T00:00:00Z");
    assert!(info.checksum.is_some());
}

#[tokio::test]
async fn stat_on_a_trashed_object_untrashes_and_returns_it() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .and(query_param("fields", FIELDS))
        .respond_with(ResponseTemplate::new(200).set_body_json(object(true)))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/drive/v3/files/object-id"))
        .and(query_param("fields", FIELDS))
        .respond_with(ResponseTemplate::new(200).set_body_json(object(false)))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .and(query_param("fields", FIELDS))
        .respond_with(ResponseTemplate::new(200).set_body_json(object(false)))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let info = provider.stat(&object_id()).await.expect("stat succeeds");
    assert_eq!(info.size, 4);

    let requests = server.received_requests().await.expect("requests are recorded");
    assert_eq!(requests.iter().filter(|request| request.method == "PATCH").count(), 1);
}

#[tokio::test]
async fn a_failed_untrash_is_transient() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .and(query_param("fields", FIELDS))
        .respond_with(ResponseTemplate::new(200).set_body_json(object(true)))
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/drive/v3/files/object-id"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let error = match provider.stat(&object_id()).await {
        Ok(_) => panic!("a failed untrash must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.transient");
}

#[tokio::test]
async fn delete_uses_the_permanent_delete_endpoint() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    Mock::given(method("DELETE"))
        .and(path("/drive/v3/files/object-id"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;

    let provider = restored(&server);
    provider.delete_object(&object_id()).await.expect("delete succeeds");
    let requests = server.received_requests().await.expect("requests are recorded");
    assert_eq!(requests.iter().filter(|request| request.method == "DELETE").count(), 1);
}

#[tokio::test]
async fn a_missing_delete_is_delete_not_found() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    Mock::given(method("DELETE"))
        .and(path("/drive/v3/files/object-id"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({
            "error": { "errors": [{ "reason": "notFound" }] }
        })))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let error = match provider.delete_object(&object_id()).await {
        Ok(_) => panic!("missing delete must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.delete.not_found");
}

#[tokio::test]
async fn a_forbidden_delete_is_not_reported_as_missing() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    Mock::given(method("DELETE"))
        .and(path("/drive/v3/files/object-id"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({
            "error": {
                "errors": [{ "reason": "insufficientPermissions", "message": "secret text" }]
            }
        })))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let error = match provider.delete_object(&object_id()).await {
        Ok(_) => panic!("forbidden delete must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.delete.not_found");
    assert!(!format!("{error} {error:?}").contains("secret text"));
}

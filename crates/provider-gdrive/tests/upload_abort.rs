#![allow(clippy::expect_used)]

mod common;

use std::sync::Arc;

use provider_api::{
    CancelFlag, MimeType, ObjectName, ProviderFactory, ProviderObjectId, StorageProvider,
    UploadSession,
};
use provider_gdrive::{CredentialBlob, GDriveConfig, GDriveFactory, GDRIVE_PIECE_ALIGNMENT};
use serde_json::json;
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const NOW: i64 = 1_700_000_000_000;
const SESSION_PATH: &str = "/upload-session/abort";

fn restored(server: &MockServer) -> Box<dyn StorageProvider> {
    let mut config = GDriveConfig::new("test-client-id", "test-client-secret");
    config.api_base_url = server.uri();
    config.token_base_url = server.uri();
    config.consent_base_url = server.uri();
    let factory = GDriveFactory::new(
        config,
        reqwest::Client::new(),
        Arc::new(common::TestClock::new(NOW)),
        common::fixed_rng(41),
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

async fn mount_begin(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path("/upload/drive/v3/files"))
        .and(query_param("uploadType", "resumable"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Location", format!("{}{SESSION_PATH}", server.uri())),
        )
        .mount(server)
        .await;
}

fn location() -> ProviderObjectId {
    ProviderObjectId::new("loc-id".to_owned()).expect("id")
}

async fn started_session(server: &MockServer) -> Box<dyn UploadSession> {
    mount_token(server).await;
    mount_begin(server).await;
    let provider = restored(server);
    let name = ObjectName::from_bytes(b"part-1").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    provider
        .begin_upload(&location(), &name, GDRIVE_PIECE_ALIGNMENT, &mime)
        .await
        .expect("begin succeeds")
}

fn delete_count(requests: &[wiremock::Request]) -> usize {
    requests
        .iter()
        .filter(|request| request.method == "DELETE" && request.url.path() == SESSION_PATH)
        .count()
}

#[tokio::test]
async fn abort_deletes_the_session_uri_and_never_puts() {
    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path(SESSION_PATH))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    let session = started_session(&server).await;

    session.abort().await.expect("abort succeeds on 2xx");

    let requests = server.received_requests().await.expect("requests are recorded");
    assert_eq!(delete_count(&requests), 1);
    assert!(requests.iter().all(|request| request.method != "PUT"));
}

#[tokio::test]
async fn abort_treats_a_missing_session_as_already_gone() {
    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path(SESSION_PATH))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    let session = started_session(&server).await;

    session.abort().await.expect("a missing session is already gone");

    let requests = server.received_requests().await.expect("requests are recorded");
    assert_eq!(delete_count(&requests), 1);
    assert!(requests.iter().all(|request| request.method != "PUT"));
}

#[tokio::test]
async fn abort_after_completion_leaves_the_drive_file_alone() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_begin(&server).await;
    Mock::given(method("PUT"))
        .and(path(SESSION_PATH))
        .and(header("content-range", "bytes 0-3/4"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "object-id",
            "name": "part-1",
            "mimeType": "application/octet-stream",
            "size": "4",
            "md5Checksum": "d41d8cd98f00b204e9800998ecf8427e",
            "createdTime": "2026-01-01T00:00:00Z",
            "modifiedTime": "2026-01-02T00:00:00Z",
            "trashed": false,
            "parents": ["loc-id"]
        })))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let name = ObjectName::from_bytes(b"part-1").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session =
        provider.begin_upload(&location(), &name, 4, &mime).await.expect("begin succeeds");
    session.send_piece(0, &[1, 2, 3, 4], &CancelFlag::new()).await.expect("the final piece");

    session.abort().await.expect("abort after completion is a no-op");

    let requests = server.received_requests().await.expect("requests are recorded");
    assert_eq!(delete_count(&requests), 0);
    assert_eq!(requests.iter().filter(|request| request.method == "PUT").count(), 1);
}

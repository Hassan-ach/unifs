#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::sync::Arc;

use serde_json::json;
use unifs_provider_api::{
    CancelFlag, MimeType, ObjectName, ProviderFactory, ProviderObjectId, StorageProvider,
};
use unifs_provider_gdrive::{
    CredentialBlob, GDriveConfig, GDriveFactory, SessionToken, GDRIVE_PIECE_ALIGNMENT,
};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const FIELDS: &str = "id,name,mimeType,size,md5Checksum,createdTime,modifiedTime,trashed";
const NOW: i64 = 1_700_000_000_000;
const SESSION_PATH: &str = "/upload-session/resume";

fn restored(server: &MockServer) -> Box<dyn StorageProvider> {
    let mut config = GDriveConfig::new("test-client-id", "test-client-secret");
    config.api_base_url = server.uri();
    config.token_base_url = server.uri();
    config.consent_base_url = server.uri();
    let factory = GDriveFactory::new(
        config,
        reqwest::Client::new(),
        Arc::new(common::TestClock::new(NOW)),
        common::fixed_rng(37),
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

fn file(total: u64) -> serde_json::Value {
    json!({
        "id": "object-id",
        "name": "part-1",
        "mimeType": "application/octet-stream",
        "size": total.to_string(),
        "md5Checksum": "d41d8cd98f00b204e9800998ecf8427e",
        "createdTime": "2026-01-01T00:00:00Z",
        "modifiedTime": "2026-01-02T00:00:00Z",
        "trashed": false,
        "parents": ["loc-id"]
    })
}

#[tokio::test]
async fn resume_queries_the_confirmed_offset_and_continues() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    Mock::given(method("PUT"))
        .and(path(SESSION_PATH))
        .and(header("content-range", "bytes */*"))
        .respond_with(ResponseTemplate::new(308).insert_header("Range", "bytes=0-262143"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path(SESSION_PATH))
        .and(header("content-range", "bytes */*"))
        .respond_with(ResponseTemplate::new(308).insert_header("Range", "bytes=0-262143"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path(SESSION_PATH))
        .and(header("content-range", "bytes 262144-262243/262244"))
        .respond_with(ResponseTemplate::new(200).set_body_json(file(262_244)))
        .mount(&server)
        .await;

    let token = SessionToken::encode(&format!("{}{SESSION_PATH}", server.uri()), 262_244)
        .expect("the token encodes");
    let provider = restored(&server);
    let mut session =
        provider.resume_upload(token.as_upload_token()).await.expect("resume succeeds");
    assert_eq!(session.confirmed_offset().await.expect("offset"), 262_144);

    let offset = session
        .send_piece(GDRIVE_PIECE_ALIGNMENT, &[3_u8; 100], &CancelFlag::new())
        .await
        .expect("the final piece is accepted");
    assert_eq!(offset, 262_244);
    let info = session.finish().await.expect("finish succeeds");
    assert_eq!(info.size, 262_244);
}

#[tokio::test]
async fn an_expired_session_is_session_missing() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    Mock::given(method("PUT"))
        .and(path(SESSION_PATH))
        .and(header("content-range", "bytes */*"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({
            "error": { "errors": [{ "reason": "notFound" }] }
        })))
        .mount(&server)
        .await;

    let token = SessionToken::encode(&format!("{}{SESSION_PATH}", server.uri()), 10)
        .expect("the token encodes");
    let provider = restored(&server);
    let error = match provider.resume_upload(token.as_upload_token()).await {
        Ok(_) => panic!("an expired session must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.upload.session_missing");
}

#[tokio::test]
async fn a_session_uri_on_another_origin_is_rejected_on_resume() {
    let server = MockServer::start().await;
    let token = SessionToken::encode("https://evil.test/session", 10).expect("the token encodes");
    let provider = restored(&server);
    let error = match provider.resume_upload(token.as_upload_token()).await {
        Ok(_) => panic!("a foreign session URI must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.upload.session_missing");
    let requests = server.received_requests().await.expect("requests are recorded");
    assert!(requests.is_empty());
}

#[tokio::test]
async fn a_session_uri_on_another_origin_is_rejected_on_begin() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    Mock::given(method("POST"))
        .and(path("/upload/drive/v3/files"))
        .and(query_param("uploadType", "resumable"))
        .respond_with(
            ResponseTemplate::new(200).insert_header("Location", "https://evil.test/session"),
        )
        .mount(&server)
        .await;

    let provider = restored(&server);
    let location = ProviderObjectId::new("loc-id".to_owned()).expect("id");
    let name = ObjectName::from_bytes(b"part-1").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let error = match provider.begin_upload(&location, &name, 10, &mime).await {
        Ok(_) => panic!("a foreign session URI must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.upload.session_missing");
    let requests = server.received_requests().await.expect("requests are recorded");
    assert!(requests.iter().all(|request| request.method != "PUT"));
}

#[tokio::test]
async fn a_zero_length_upload_is_begin_then_finish_with_content_length_zero() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    Mock::given(method("POST"))
        .and(path("/upload/drive/v3/files"))
        .and(query_param("uploadType", "resumable"))
        .and(query_param("fields", FIELDS))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Location", format!("{}{SESSION_PATH}", server.uri())),
        )
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path(SESSION_PATH))
        .respond_with(ResponseTemplate::new(200).set_body_json(file(0)))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let location = ProviderObjectId::new("loc-id".to_owned()).expect("id");
    let name = ObjectName::from_bytes(b"part-1").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let session = provider.begin_upload(&location, &name, 0, &mime).await.expect("begin succeeds");
    assert!(session.token().len() > 1);
    let info = session.finish().await.expect("finish succeeds");
    assert_eq!(info.size, 0);

    let requests = server.received_requests().await.expect("requests are recorded");
    let puts: Vec<&wiremock::Request> =
        requests.iter().filter(|request| request.method == "PUT").collect();
    assert_eq!(puts.len(), 1);
    assert!(puts[0].body.is_empty());
    assert!(puts[0].headers.get("content-range").is_none());
    assert_eq!(
        puts[0].headers.get("content-length").and_then(|value| value.to_str().ok()),
        Some("0")
    );
}

#[tokio::test]
async fn finish_before_the_total_size_is_upload_incomplete() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    Mock::given(method("POST"))
        .and(path("/upload/drive/v3/files"))
        .and(query_param("uploadType", "resumable"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Location", format!("{}{SESSION_PATH}", server.uri())),
        )
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path(SESSION_PATH))
        .and(header("content-range", "bytes */*"))
        .respond_with(ResponseTemplate::new(308))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let location = ProviderObjectId::new("loc-id".to_owned()).expect("id");
    let name = ObjectName::from_bytes(b"part-1").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let session = provider.begin_upload(&location, &name, 10, &mime).await.expect("begin succeeds");
    let error = match session.finish().await {
        Ok(_) => panic!("an incomplete upload must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.upload.incomplete");
    assert_eq!(error.context().confirmed_offset(), Some(0));
    assert_eq!(error.context().total_size(), Some(10));
}

#[tokio::test]
async fn a_short_non_final_piece_is_rejected_before_any_network_call() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    Mock::given(method("POST"))
        .and(path("/upload/drive/v3/files"))
        .and(query_param("uploadType", "resumable"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Location", format!("{}{SESSION_PATH}", server.uri())),
        )
        .mount(&server)
        .await;

    let provider = restored(&server);
    let location = ProviderObjectId::new("loc-id".to_owned()).expect("id");
    let name = ObjectName::from_bytes(b"part-1").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session =
        provider.begin_upload(&location, &name, 262_244, &mime).await.expect("begin succeeds");
    let error = match session.send_piece(0, &[0_u8; 100], &CancelFlag::new()).await {
        Ok(_) => panic!("a short non-final piece must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.upload.piece_rule");
    assert_eq!(error.detail(), "misaligned");

    let requests = server.received_requests().await.expect("requests are recorded");
    assert!(requests.iter().all(|request| request.method != "PUT"));
}

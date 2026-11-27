#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::sync::Arc;

use serde_json::json;
use unifs_provider_api::{
    ByteRange, CancelFlag, ProviderFactory, ProviderObjectId, StorageProvider,
};
use unifs_provider_gdrive::{CredentialBlob, GDriveConfig, GDriveFactory};
use wiremock::matchers::{header, method, path, query_param};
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

fn metadata(size: u64) -> serde_json::Value {
    json!({
        "id": "object-id",
        "name": "part-1",
        "mimeType": "application/octet-stream",
        "size": size.to_string(),
        "md5Checksum": "d41d8cd98f00b204e9800998ecf8427e",
        "createdTime": "2026-01-01T00:00:00Z",
        "modifiedTime": "2026-01-01T00:00:00Z",
        "trashed": false,
        "parents": ["loc-id"]
    })
}

async fn mount_metadata(server: &MockServer, size: u64) {
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .and(query_param("fields", FIELDS))
        .respond_with(ResponseTemplate::new(200).set_body_json(metadata(size)))
        .mount(server)
        .await;
}

fn object_id() -> ProviderObjectId {
    ProviderObjectId::new("object-id".to_owned()).expect("id")
}

#[tokio::test]
async fn full_download_streams_every_byte() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_metadata(&server, 6).await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .and(query_param("alt", "media"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"abcdef".to_vec()))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let mut body = provider.open_download(&object_id(), None).await.expect("open succeeds");
    let mut collected = Vec::new();
    loop {
        let chunk = body.read_chunk(4, &CancelFlag::new()).await.expect("read succeeds");
        if chunk.is_empty() {
            break;
        }
        assert!(chunk.len() <= 4);
        collected.extend_from_slice(&chunk);
    }
    assert_eq!(collected, b"abcdef");

    let requests = server.received_requests().await.expect("requests are recorded");
    let metadata_request = requests
        .iter()
        .find(|request| {
            request.url.path() == "/drive/v3/files/object-id"
                && request.url.query_pairs().any(|(name, _)| name == "fields")
        })
        .expect("metadata is read with explicit fields");
    assert!(metadata_request.url.query_pairs().any(|(name, _)| name == "fields"));
    let media = requests
        .iter()
        .find(|request| request.url.query_pairs().any(|(name, _)| name == "alt"))
        .expect("media is read");
    assert!(media.headers.get("range").is_none(), "a full read sends no Range");
}

#[tokio::test]
async fn ranged_download_returns_only_the_window() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_metadata(&server, 10).await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .and(query_param("alt", "media"))
        .and(header("range", "bytes=2-4"))
        .respond_with(
            ResponseTemplate::new(206)
                .insert_header("Content-Range", "bytes 2-4/10")
                .set_body_bytes(b"cde".to_vec()),
        )
        .mount(&server)
        .await;

    let provider = restored(&server);
    let mut body = provider
        .open_download(&object_id(), Some(ByteRange { start: 2, max_len: 3 }))
        .await
        .expect("open succeeds");
    let chunk = body.read_chunk(16, &CancelFlag::new()).await.expect("read succeeds");
    assert_eq!(chunk, b"cde");
    let empty = body.read_chunk(16, &CancelFlag::new()).await.expect("read succeeds");
    assert!(empty.is_empty());
}

#[tokio::test]
async fn a_200_response_to_a_range_request_skips_to_the_start() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_metadata(&server, 10).await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .and(query_param("alt", "media"))
        .and(header("range", "bytes=2-4"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"abcdefghij".to_vec()))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let mut body = provider
        .open_download(&object_id(), Some(ByteRange { start: 2, max_len: 3 }))
        .await
        .expect("open succeeds");
    let chunk = body.read_chunk(16, &CancelFlag::new()).await.expect("read succeeds");
    assert_eq!(chunk, b"cde");
    let empty = body.read_chunk(16, &CancelFlag::new()).await.expect("read succeeds");
    assert!(empty.is_empty());
}

#[tokio::test]
async fn a_206_with_the_wrong_content_range_is_transient() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_metadata(&server, 10).await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .and(query_param("alt", "media"))
        .and(header("range", "bytes=2-4"))
        .respond_with(
            ResponseTemplate::new(206)
                .insert_header("Content-Range", "bytes 3-5/10")
                .set_body_bytes(b"def".to_vec()),
        )
        .mount(&server)
        .await;

    let provider = restored(&server);
    let error = match provider
        .open_download(&object_id(), Some(ByteRange { start: 2, max_len: 3 }))
        .await
    {
        Ok(_) => panic!("the wrong window must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.transient");
}

#[tokio::test]
async fn a_206_window_shorter_than_requested_is_download_short() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_metadata(&server, 10).await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .and(query_param("alt", "media"))
        .and(header("range", "bytes=2-4"))
        .respond_with(
            ResponseTemplate::new(206)
                .insert_header("Content-Range", "bytes 2-2/10")
                .set_body_bytes(b"c".to_vec()),
        )
        .mount(&server)
        .await;

    let provider = restored(&server);
    let mut body = provider
        .open_download(&object_id(), Some(ByteRange { start: 2, max_len: 3 }))
        .await
        .expect("open succeeds");
    let error = match body.read_chunk(16, &CancelFlag::new()).await {
        Ok(_) => panic!("a short window must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.download.short");
}

#[tokio::test]
async fn a_range_longer_than_the_object_stops_at_the_last_byte() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_metadata(&server, 10).await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .and(query_param("alt", "media"))
        .and(header("range", "bytes=2-9"))
        .respond_with(
            ResponseTemplate::new(206)
                .insert_header("Content-Range", "bytes 2-9/10")
                .set_body_bytes(b"cdefghij".to_vec()),
        )
        .mount(&server)
        .await;

    let provider = restored(&server);
    let mut body = provider
        .open_download(&object_id(), Some(ByteRange { start: 2, max_len: u64::MAX }))
        .await
        .expect("open succeeds");
    let chunk = body.read_chunk(16, &CancelFlag::new()).await.expect("read succeeds");
    assert_eq!(chunk, b"cdefghij");
}

#[tokio::test]
async fn a_start_past_the_end_is_an_empty_body_without_a_media_call() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_metadata(&server, 6).await;

    let provider = restored(&server);
    let mut body = provider
        .open_download(&object_id(), Some(ByteRange { start: 6, max_len: 3 }))
        .await
        .expect("open succeeds");
    let chunk = body.read_chunk(16, &CancelFlag::new()).await.expect("read succeeds");
    assert!(chunk.is_empty());

    let requests = server.received_requests().await.expect("requests are recorded");
    assert!(requests
        .iter()
        .all(|request| !request.url.query_pairs().any(|(name, _)| name == "alt")));
}

#[tokio::test]
async fn a_zero_length_object_delivers_an_empty_body_without_a_media_call() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_metadata(&server, 0).await;

    let provider = restored(&server);
    let mut body = provider.open_download(&object_id(), None).await.expect("open succeeds");
    let chunk = body.read_chunk(16, &CancelFlag::new()).await.expect("read succeeds");
    assert!(chunk.is_empty());

    let requests = server.received_requests().await.expect("requests are recorded");
    assert!(requests
        .iter()
        .all(|request| !request.url.query_pairs().any(|(name, _)| name == "alt")));
}

#[tokio::test]
async fn a_zero_length_range_is_rejected_even_on_a_zero_length_object() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_metadata(&server, 0).await;

    let provider = restored(&server);
    let error = match provider
        .open_download(&object_id(), Some(ByteRange { start: 0, max_len: 0 }))
        .await
    {
        Ok(_) => panic!("a zero-length range must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.download.range_empty");
}

#[tokio::test]
async fn an_absent_object_is_download_not_found() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({
            "error": { "errors": [{ "reason": "notFound" }] }
        })))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let error = match provider.open_download(&object_id(), None).await {
        Ok(_) => panic!("absent object must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.download.not_found");
}

#[tokio::test]
async fn a_body_shorter_than_the_plan_is_download_short() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_metadata(&server, 6).await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .and(query_param("alt", "media"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"abc".to_vec()))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let mut body = provider.open_download(&object_id(), None).await.expect("open succeeds");
    let error = match body.read_chunk(16, &CancelFlag::new()).await {
        Ok(_) => panic!("a short body must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.download.short");
}

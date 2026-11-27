#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::sync::Arc;

use serde_json::json;
use unifs_provider_api::{
    MimeType, ObjectName, ProviderFactory, ProviderObjectId, StorageProvider,
};
use unifs_provider_gdrive::{
    CredentialBlob, GDriveConfig, GDriveFactory, SessionToken, GDRIVE_PIECE_ALIGNMENT,
};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const FIELDS: &str = "id,name,mimeType,size,md5Checksum,createdTime,modifiedTime,trashed";
const NOW: i64 = 1_700_000_000_000;
const SESSION_PATH: &str = "/upload-session/abc";

fn restored(server: &MockServer) -> Box<dyn StorageProvider> {
    let mut config = GDriveConfig::new("test-client-id", "test-client-secret");
    config.api_base_url = server.uri();
    config.token_base_url = server.uri();
    config.consent_base_url = server.uri();
    let factory = GDriveFactory::new(
        config,
        reqwest::Client::new(),
        Arc::new(common::TestClock::new(NOW)),
        common::fixed_rng(31),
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

fn completed_file(total: usize) -> serde_json::Value {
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
async fn a_308_that_confirms_less_than_the_piece_is_transient() {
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
        .and(header("content-range", "bytes 0-262143/262144"))
        .respond_with(ResponseTemplate::new(308).insert_header("Range", "bytes=0-100"))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let location = ProviderObjectId::new("loc-id".to_owned()).expect("id");
    let name = ObjectName::from_bytes(b"part-1").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session = provider
        .begin_upload(&location, &name, GDRIVE_PIECE_ALIGNMENT, &mime)
        .await
        .expect("begin succeeds");
    let piece = vec![0_u8; GDRIVE_PIECE_ALIGNMENT as usize];
    let error = session
        .send_piece(0, &piece, &unifs_provider_api::CancelFlag::new())
        .await
        .expect_err("a partial confirmation must fail");
    assert_eq!(error.code(), "provider.transient");
}

#[tokio::test]
async fn an_aligned_but_short_308_confirmation_is_transient() {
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
        .and(header("content-range", "bytes 0-262143/524288"))
        .respond_with(ResponseTemplate::new(308).insert_header("Range", "bytes=0-131071"))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let location = ProviderObjectId::new("loc-id".to_owned()).expect("id");
    let name = ObjectName::from_bytes(b"part-1").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session =
        provider.begin_upload(&location, &name, 524_288, &mime).await.expect("begin succeeds");
    let piece = vec![0_u8; GDRIVE_PIECE_ALIGNMENT as usize];
    let error = session
        .send_piece(0, &piece, &unifs_provider_api::CancelFlag::new())
        .await
        .expect_err("a partial confirmation must fail");
    assert_eq!(error.code(), "provider.transient");
}

#[tokio::test]
async fn a_minimal_completion_resource_is_refetched_with_explicit_fields() {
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
        .and(header("content-range", "bytes 0-3/4"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "object-id",
            "name": "part-1",
            "mimeType": "application/octet-stream"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .and(query_param("fields", FIELDS))
        .respond_with(ResponseTemplate::new(200).set_body_json(completed_file(4)))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let location = ProviderObjectId::new("loc-id".to_owned()).expect("id");
    let name = ObjectName::from_bytes(b"part-1").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session =
        provider.begin_upload(&location, &name, 4, &mime).await.expect("begin succeeds");
    let offset = session
        .send_piece(0, &[1, 2, 3, 4], &unifs_provider_api::CancelFlag::new())
        .await
        .expect("the final piece is accepted");
    assert_eq!(offset, 4);
    let info = session.finish().await.expect("finish succeeds");
    assert_eq!(info.size, 4);

    let requests = server.received_requests().await.expect("requests are recorded");
    assert_eq!(
        requests.iter().filter(|request| request.url.path() == "/drive/v3/files/object-id").count(),
        1
    );
}

#[tokio::test]
async fn begin_send_and_finish_upload_two_aligned_pieces() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    Mock::given(method("POST"))
        .and(path("/upload/drive/v3/files"))
        .and(query_param("uploadType", "resumable"))
        .and(query_param("fields", FIELDS))
        .and(header("x-upload-content-type", "application/octet-stream"))
        .and(header("x-upload-content-length", "262244"))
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
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path(SESSION_PATH))
        .and(header("content-range", "bytes 0-262143/262244"))
        .respond_with(ResponseTemplate::new(308).insert_header("Range", "bytes=0-262143"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path(SESSION_PATH))
        .and(header("content-range", "bytes 262144-262243/262244"))
        .respond_with(ResponseTemplate::new(200).set_body_json(completed_file(262_244)))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    let provider = restored(&server);
    let location = ProviderObjectId::new("loc-id".to_owned()).expect("id");
    let name = ObjectName::from_bytes(b"part-1").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session =
        provider.begin_upload(&location, &name, 262_244, &mime).await.expect("begin succeeds");
    assert_eq!(session.confirmed_offset().await.expect("offset is known"), 0);

    let token = SessionToken::decode(session.token().bytes()).expect("the token decodes");
    assert!(token.session_uri().ends_with(SESSION_PATH));

    let first = vec![7_u8; GDRIVE_PIECE_ALIGNMENT as usize];
    let offset = session
        .send_piece(0, &first, &unifs_provider_api::CancelFlag::new())
        .await
        .expect("the first piece is accepted");
    assert_eq!(offset, GDRIVE_PIECE_ALIGNMENT);

    let final_piece = vec![9_u8; 100];
    let offset = session
        .send_piece(GDRIVE_PIECE_ALIGNMENT, &final_piece, &unifs_provider_api::CancelFlag::new())
        .await
        .expect("the final piece is accepted");
    assert_eq!(offset, 262_244);

    let info = session.finish().await.expect("finish succeeds");
    assert_eq!(info.provider_object_id, b"object-id");
    assert_eq!(info.name, b"part-1");
    assert_eq!(info.size, 262_244);
    assert_eq!(info.created_at.original_string, "2026-01-01T00:00:00Z");
    assert_eq!(info.modified_at.original_string, "2026-01-02T00:00:00Z");
    assert_eq!(
        info.checksum.expect("a checksum is present").digest,
        vec![
            0xd4, 0x1d, 0x8c, 0xd9, 0x8f, 0x00, 0xb2, 0x04, 0xe9, 0x80, 0x09, 0x98, 0xec, 0xf8,
            0x42, 0x7e
        ]
    );

    let requests = server.received_requests().await.expect("requests are recorded");
    let begin = requests
        .iter()
        .find(|request| request.url.path() == "/upload/drive/v3/files")
        .expect("begin is called");
    let body: serde_json::Value = serde_json::from_slice(&begin.body).expect("metadata is JSON");
    assert_eq!(body["name"], "part-1");
    assert_eq!(body["mimeType"], "application/octet-stream");
    assert_eq!(body["parents"][0], "loc-id");
    let puts: Vec<&wiremock::Request> = requests
        .iter()
        .filter(|request| {
            request.method == "PUT"
                && request
                    .headers
                    .get("content-range")
                    .and_then(|value| value.to_str().ok())
                    .is_some_and(|value| !value.contains("*/*"))
        })
        .collect();
    assert_eq!(puts.len(), 2);
    assert_eq!(puts[0].body.len(), GDRIVE_PIECE_ALIGNMENT as usize);
    assert_eq!(puts[1].body.len(), 100);
}

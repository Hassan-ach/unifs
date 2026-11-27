#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::sync::Arc;

use serde_json::json;
use unifs_provider_api::{CancelFlag, MimeType, ObjectName, ProviderFactory, ProviderObjectId};
use unifs_provider_gdrive::{CredentialBlob, GDriveConfig, GDriveFactory, GDRIVE_PIECE_ALIGNMENT};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const FIELDS: &str = "id,name,mimeType,size,md5Checksum,createdTime,modifiedTime,trashed,parents";
const NOW: i64 = 1_700_000_000_000;
const SESSION_PATH: &str = "/upload-session/renew";

fn restored(server: &MockServer) -> Box<dyn unifs_provider_api::StorageProvider> {
    let mut config = GDriveConfig::new("test-client-id", "test-client-secret");
    config.api_base_url = server.uri();
    config.token_base_url = server.uri();
    config.consent_base_url = server.uri();
    let factory = GDriveFactory::new(
        config,
        reqwest::Client::new(),
        Arc::new(common::TestClock::new(NOW)),
        common::fixed_rng(67),
    );
    let blob = CredentialBlob::encode_refresh_token("refresh-token-1").expect("the blob encodes");
    factory.restore(blob.bytes()).expect("the provider restores")
}

async fn mount_token(server: &MockServer, access_token: &str) {
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": access_token,
            "expires_in": 3600
        })))
        .up_to_n_times(1)
        .mount(server)
        .await;
}

#[tokio::test]
async fn a_401_mid_send_refreshes_and_returns_transient_without_advancing() {
    let server = MockServer::start().await;
    mount_token(&server, "access-token-1").await;
    mount_token(&server, "access-token-2").await;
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
        .and(header("authorization", "Bearer access-token-1"))
        .and(header("content-range", "bytes 0-262143/262144"))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({
            "error": { "errors": [{ "reason": "authError" }] }
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path(SESSION_PATH))
        .and(header("authorization", "Bearer access-token-2"))
        .and(header("content-range", "bytes */*"))
        .respond_with(ResponseTemplate::new(308))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path(SESSION_PATH))
        .and(header("authorization", "Bearer access-token-2"))
        .and(header("content-range", "bytes 0-262143/262144"))
        .respond_with(ResponseTemplate::new(308).insert_header("Range", "bytes=0-262143"))
        .up_to_n_times(1)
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
        .send_piece(0, &piece, &CancelFlag::new())
        .await
        .expect_err("the mid-send 401 returns transient");
    assert_eq!(error.code(), "provider.transient");
    assert_eq!(session.confirmed_offset().await.expect("offset is readable"), 0);

    let offset = session
        .send_piece(0, &piece, &CancelFlag::new())
        .await
        .expect("the core resends from the confirmed offset");
    assert_eq!(offset, GDRIVE_PIECE_ALIGNMENT);

    let requests = server.received_requests().await.expect("requests are recorded");
    assert_eq!(requests.iter().filter(|request| request.url.path() == "/token").count(), 2);
}

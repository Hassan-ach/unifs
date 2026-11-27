#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::io::Write;
use std::sync::{Arc, Mutex};

use serde_json::json;
use unifs_provider_api::{ProviderFactory, ProviderObjectId};
use unifs_provider_gdrive::{CredentialBlob, GDriveConfig, GDriveFactory};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const NOW: i64 = 1_700_000_000_000;

#[derive(Clone)]
struct SharedBuffer(Arc<Mutex<Vec<u8>>>);

impl Write for SharedBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().map_err(|_| std::io::Error::other("poisoned"))?.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn restored(server: &MockServer) -> Box<dyn unifs_provider_api::StorageProvider> {
    let mut config = GDriveConfig::new("test-client-id", "test-client-secret");
    config.api_base_url = server.uri();
    config.token_base_url = server.uri();
    config.consent_base_url = server.uri();
    let factory = GDriveFactory::new(
        config,
        reqwest::Client::new(),
        Arc::new(common::TestClock::new(NOW)),
        common::fixed_rng(61),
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
        "modifiedTime": "2026-01-01T00:00:00Z",
        "trashed": trashed,
        "parents": ["loc-id"]
    })
}

#[tokio::test]
async fn warn_logs_name_the_object_but_never_drive_text_or_secrets() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    Mock::given(method("DELETE"))
        .and(path("/drive/v3/files/object-id"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({
            "error": {
                "errors": [{
                    "reason": "insufficientPermissions",
                    "message": "secret text refresh-token-1 access-token-1"
                }]
            }
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .respond_with(ResponseTemplate::new(200).set_body_json(object(true)))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/drive/v3/files/object-id"))
        .respond_with(ResponseTemplate::new(200).set_body_json(object(false)))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .respond_with(ResponseTemplate::new(200).set_body_json(object(false)))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/upload/drive/v3/files"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Location", format!("{}/upload-session/abc", server.uri())),
        )
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/upload-session/abc"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({
            "error": {
                "errors": [{
                    "reason": "userRateLimitExceeded",
                    "message": "secret text refresh-token-1 access-token-1"
                }]
            }
        })))
        .mount(&server)
        .await;

    let buffer = Arc::new(Mutex::new(Vec::new()));
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer({
            let buffer = Arc::clone(&buffer);
            move || SharedBuffer(Arc::clone(&buffer))
        })
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let config = common::config(&server.uri());
    assert!(!format!("{config:?}").contains("test-client-secret"));

    let provider = restored(&server);
    let id = ProviderObjectId::new("object-id".to_owned()).expect("id");
    let error = provider.delete_object(&id).await.expect_err("forbidden delete fails");
    assert_eq!(error.code(), "provider.delete.not_found");
    provider.stat(&id).await.expect("trashed stat succeeds");

    let location = ProviderObjectId::new("loc-id".to_owned()).expect("id");
    let name = unifs_provider_api::ObjectName::from_bytes(b"part-1").expect("name");
    let mime = unifs_provider_api::MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session =
        provider.begin_upload(&location, &name, 4, &mime).await.expect("begin succeeds");
    let error = session
        .send_piece(0, &[0_u8; 4], &unifs_provider_api::CancelFlag::new())
        .await
        .expect_err("the rate limit fails");
    assert_eq!(error.code(), "provider.rate_limited");

    let captured = String::from_utf8(buffer.lock().expect("the buffer is healthy").clone())
        .expect("logs are UTF-8");
    assert!(captured.contains("object-id"), "logs name the object: {captured}");
    assert!(captured.contains("part-1"), "logs name the trashed object: {captured}");
    assert!(!captured.contains("secret text"), "Drive text leaks: {captured}");
    assert!(!captured.contains("refresh-token-1"), "refresh token leaks: {captured}");
    assert!(!captured.contains("access-token-1"), "access token leaks: {captured}");
    assert!(!captured.contains("auth-code"), "authorization code leaks: {captured}");
    assert!(!captured.contains("upload-session/abc"), "session URI leaks: {captured}");
}

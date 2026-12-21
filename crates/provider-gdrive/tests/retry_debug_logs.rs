#![allow(clippy::expect_used)]

mod common;

use std::io::Write;
use std::sync::{Arc, Mutex};

use provider_api::{ProviderFactory, ProviderObjectId};
use provider_gdrive::{CredentialBlob, GDriveConfig, GDriveFactory};
use serde_json::json;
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

fn restored(server: &MockServer) -> Box<dyn provider_api::StorageProvider> {
    let mut config = GDriveConfig::new("test-client-id", "test-client-secret");
    config.api_base_url = server.uri();
    config.token_base_url = server.uri();
    config.consent_base_url = server.uri();
    let factory = GDriveFactory::new(
        config,
        reqwest::Client::new(),
        Arc::new(common::TestClock::new(NOW)),
        common::fixed_rng(62),
    );
    let blob = CredentialBlob::encode_refresh_token("refresh-token-1").expect("the blob encodes");
    factory.restore(blob.bytes()).expect("the provider restores")
}

#[tokio::test]
async fn failed_responses_and_refresh_retries_are_debug_logged_without_secrets() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "access-token-1",
            "expires_in": 3600
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .respond_with(ResponseTemplate::new(401))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/object-id"))
        .respond_with(ResponseTemplate::new(403).insert_header("Retry-After", "2").set_body_json(
            json!({
                "error": {
                    "errors": [{
                        "reason": "userRateLimitExceeded",
                        "message": "secret text refresh-token-1 access-token-1"
                    }]
                }
            }),
        ))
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

    let provider = restored(&server);
    let id = ProviderObjectId::new("object-id".to_owned()).expect("id");
    let error = provider.stat(&id).await.expect_err("the throttled stat fails");
    assert_eq!(error.code(), "provider.rate_limited");

    let captured = String::from_utf8(buffer.lock().expect("the buffer is healthy").clone())
        .expect("UTF-8 logs");
    assert!(captured.contains("drive.request_retried_after_token_refresh"), "{captured}");
    assert!(captured.contains("drive.response_failed"), "{captured}");
    assert!(captured.contains("status=403"), "{captured}");
    assert!(captured.contains("operation=Stat"), "{captured}");
    assert!(captured.contains("reason=userRateLimitExceeded"), "{captured}");
    assert!(captured.contains("error_code=provider.rate_limited"), "{captured}");
    assert!(captured.contains("retry_after_ms=2000"), "{captured}");
    assert!(!captured.contains("secret text"), "Drive text leaks: {captured}");
    assert!(!captured.contains("refresh-token-1"), "refresh token leaks: {captured}");
    assert!(!captured.contains("access-token-1"), "access token leaks: {captured}");
    assert!(!captured.contains(&server.uri()), "the request URL leaks: {captured}");
}

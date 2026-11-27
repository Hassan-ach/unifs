#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::fs;
use std::sync::Arc;

use serde_json::json;
use unifs_provider_api::{ProviderFactory, QuotaState};
use unifs_provider_gdrive::{map_quota, CredentialBlob, GDriveFactory};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn quota_rows() -> Vec<(Option<serde_json::Value>, QuotaState)> {
    let text = fs::read_to_string("tests/fixtures/quota_rows.txt").expect("the fixture exists");
    let mut rows = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split('|').collect();
        let [storage_text, state, total, used] = parts.as_slice() else {
            panic!("fixture row shape: {line}");
        };
        let storage = if storage_text.is_empty() {
            None
        } else {
            Some(serde_json::from_str(storage_text).expect("fixture JSON parses"))
        };
        let quota = match *state {
            "Finite" => QuotaState::Finite {
                total_bytes: total.parse().expect("total is numeric"),
                used_bytes: used.parse().expect("used is numeric"),
            },
            "Unlimited" => {
                QuotaState::Unlimited { used_bytes: used.parse().expect("used is numeric") }
            }
            "Unknown" => QuotaState::Unknown {
                used_bytes: if used.is_empty() {
                    None
                } else {
                    Some(used.parse().expect("used is numeric"))
                },
            },
            other => panic!("unknown quota state {other}"),
        };
        rows.push((storage, quota));
    }
    rows
}

#[test]
fn quota_mapping_matches_every_fixture_row() {
    let rows = quota_rows();
    assert_eq!(rows.len(), 9);
    for (storage, expected) in rows {
        assert_eq!(map_quota(storage.as_ref()), expected, "storage {storage:?}");
    }
}

fn factory(server: &MockServer, clock: Arc<common::TestClock>) -> GDriveFactory {
    GDriveFactory::new(
        common::config(&server.uri()),
        reqwest::Client::new(),
        clock,
        common::fixed_rng(19),
    )
}

fn restored(
    server: &MockServer,
    clock: Arc<common::TestClock>,
) -> Box<dyn unifs_provider_api::StorageProvider> {
    let blob = CredentialBlob::encode_refresh_token("refresh-token-1").expect("the blob encodes");
    factory(server, clock).restore(blob.bytes()).expect("the provider restores")
}

async fn mount_account(server: &MockServer, body: serde_json::Value) {
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "access-token-1",
            "expires_in": 3600
        })))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/about"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

#[tokio::test]
async fn account_info_reads_finite_quota_and_the_display_identifier() {
    let server = MockServer::start().await;
    mount_account(
        &server,
        json!({
            "user": { "emailAddress": "user@example.com" },
            "storageQuota": { "limit": "1000", "usage": "100" }
        }),
    )
    .await;
    let provider = restored(&server, Arc::new(common::TestClock::new(1_700_000_000_000)));
    let info = provider.account_info().await.expect("account info succeeds");
    assert_eq!(info.display_identifier.as_str(), "user@example.com");
    assert_eq!(info.quota, QuotaState::Finite { total_bytes: 1000, used_bytes: 100 });
    let request = server
        .received_requests()
        .await
        .expect("requests are recorded")
        .into_iter()
        .find(|request| request.url.path() == "/drive/v3/about")
        .expect("about is called");
    let fields = request
        .url
        .query_pairs()
        .find(|(name, _)| name == "fields")
        .map(|(_, value)| value.into_owned());
    assert_eq!(fields, Some("storageQuota,user(emailAddress,displayName,permissionId)".to_owned()));
}

#[tokio::test]
async fn an_oversized_metadata_body_is_transient() {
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
        .and(path("/drive/v3/about"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![b'a'; 1_048_577]))
        .mount(&server)
        .await;

    let provider = restored(&server, Arc::new(common::TestClock::new(1_700_000_000_000)));
    let error = match provider.account_info().await {
        Ok(_) => panic!("an oversized body must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.transient");
}

#[tokio::test]
async fn account_info_maps_unlimited_and_unknown_quota() {
    let cases = [
        (
            json!({
                "user": { "displayName": "Fallback Name" },
                "storageQuota": { "usage": "100" }
            }),
            QuotaState::Unlimited { used_bytes: 100 },
            "Fallback Name",
        ),
        (
            json!({ "user": { "permissionId": "permission-1" } }),
            QuotaState::Unknown { used_bytes: None },
            "permission-1",
        ),
    ];
    for (body, expected_quota, expected_display) in cases {
        let server = MockServer::start().await;
        mount_account(&server, body).await;
        let provider = restored(&server, Arc::new(common::TestClock::new(1_700_000_000_000)));
        let info = provider.account_info().await.expect("account info succeeds");
        assert_eq!(info.quota, expected_quota);
        assert_eq!(info.display_identifier.as_str(), expected_display);
    }
}

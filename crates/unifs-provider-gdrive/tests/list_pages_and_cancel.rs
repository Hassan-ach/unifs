#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::sync::Arc;

use serde_json::json;
use unifs_provider_api::{
    CancelFlag, PageRequest, ProviderFactory, ProviderObjectId, StorageProvider,
};
use unifs_provider_gdrive::{q_escape_parent, CredentialBlob, GDriveConfig, GDriveFactory};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const FIELDS: &str = "id,name,mimeType,size,md5Checksum,createdTime,modifiedTime,trashed,parents";
const NOW: i64 = 1_700_000_000_000;

fn raw_parent_q(parent: &str) -> String {
    let encoded = q_escape_parent(parent);
    let url = url::Url::parse(&format!("http://example.test/?q={encoded}"))
        .expect("the encoded q parses");
    url.query_pairs()
        .find(|(key, _)| key == "q")
        .map(|(_, value)| value.into_owned())
        .expect("q is present")
}

fn restored(server: &MockServer) -> Box<dyn StorageProvider> {
    let mut config = GDriveConfig::new("test-client-id", "test-client-secret");
    config.api_base_url = server.uri();
    config.token_base_url = server.uri();
    config.consent_base_url = server.uri();
    let factory = GDriveFactory::new(
        config,
        reqwest::Client::new(),
        Arc::new(common::TestClock::new(NOW)),
        common::fixed_rng(47),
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

async fn mount_folder(server: &MockServer, id: &str) {
    Mock::given(method("GET"))
        .and(path(format!("/drive/v3/files/{id}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": id,
            "name": "Data",
            "mimeType": "application/vnd.google-apps.folder",
            "trashed": false
        })))
        .mount(server)
        .await;
}

fn object(id: &str, trashed: bool) -> serde_json::Value {
    json!({
        "id": id,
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

fn location() -> ProviderObjectId {
    ProviderObjectId::new("loc-id".to_owned()).expect("id")
}

#[tokio::test]
async fn pages_advance_with_the_drive_next_token() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_folder(&server, "loc-id").await;
    let q = raw_parent_q("loc-id");
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param("q", &q))
        .and(query_param("pageSize", "2"))
        .and(query_param("fields", FIELDS))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "files": [object("id-1", false), object("id-2", false)],
            "nextPageToken": "token-2"
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param("q", &q))
        .and(query_param("pageSize", "2"))
        .and(query_param("pageToken", "token-2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "files": [object("id-3", false)]
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    let provider = restored(&server);
    let first = provider
        .list_page(&location(), &PageRequest { page_size: 2, page_token: None }, &CancelFlag::new())
        .await
        .expect("the first page succeeds");
    assert_eq!(first.items.len(), 2);
    assert_eq!(first.next_token.as_deref(), Some("token-2"));

    let second = provider
        .list_page(
            &location(),
            &PageRequest { page_size: 2, page_token: Some("token-2".to_owned()) },
            &CancelFlag::new(),
        )
        .await
        .expect("the second page succeeds");
    assert_eq!(second.items.len(), 1);
    assert_eq!(second.next_token, None);
}

#[tokio::test]
async fn a_preset_cancel_flag_returns_before_any_network_call() {
    let server = MockServer::start().await;
    let provider = restored(&server);
    let cancel = CancelFlag::new();
    cancel.set();
    let error = match provider
        .list_page(&location(), &PageRequest { page_size: 10, page_token: None }, &cancel)
        .await
    {
        Ok(_) => panic!("cancelled list must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.cancelled");

    let requests = server.received_requests().await.expect("requests are recorded");
    assert!(requests.is_empty());
}

#[tokio::test]
async fn a_trashed_list_item_is_untrashed_and_included() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_folder(&server, "loc-id").await;
    let q = raw_parent_q("loc-id");
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param("q", &q))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "files": [object("id-1", true)]
        })))
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/drive/v3/files/id-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(object("id-1", false)))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let page = provider
        .list_page(
            &location(),
            &PageRequest { page_size: 10, page_token: None },
            &CancelFlag::new(),
        )
        .await
        .expect("the page succeeds");
    assert_eq!(page.items.len(), 1);
    let requests = server.received_requests().await.expect("requests are recorded");
    assert_eq!(requests.iter().filter(|request| request.method == "PATCH").count(), 1);
}

#[tokio::test]
async fn an_unknown_location_is_not_found() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files/missing-loc"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({
            "error": { "errors": [{ "reason": "notFound" }] }
        })))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let error = match provider
        .list_page(
            &ProviderObjectId::new("missing-loc".to_owned()).expect("id"),
            &PageRequest { page_size: 10, page_token: None },
            &CancelFlag::new(),
        )
        .await
    {
        Ok(_) => panic!("unknown location must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.location.not_found");
}

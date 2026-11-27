#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::sync::Arc;

use serde_json::json;
use unifs_provider_api::{ObjectName, ProviderFactory, StorageProvider};
use unifs_provider_gdrive::{q_escape_name_eq, CredentialBlob, GDriveConfig, GDriveFactory};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const FIELDS: &str = "id,name,mimeType,size,md5Checksum,createdTime,modifiedTime,trashed";
const NOW: i64 = 1_700_000_000_000;

fn raw_q(name: &str, parent: &str) -> String {
    let encoded = q_escape_name_eq(name, parent);
    let url = url::Url::parse(&format!("http://example.test/?q={encoded}"))
        .expect("the encoded q parses");
    url.query_pairs()
        .find(|(key, _)| key == "q")
        .map(|(_, value)| value.into_owned())
        .expect("the q parameter is present")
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
        common::fixed_rng(29),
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

fn object(id: &str, name: &str, created: &str, modified: &str, trashed: bool) -> serde_json::Value {
    json!({
        "id": id,
        "name": name,
        "mimeType": "text/plain",
        "size": "4",
        "md5Checksum": "d41d8cd98f00b204e9800998ecf8427e",
        "createdTime": created,
        "modifiedTime": modified,
        "trashed": trashed,
        "parents": ["loc-id"]
    })
}

#[tokio::test]
async fn matches_are_ordered_by_creation_then_name_then_id() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_folder(&server, "loc-id").await;
    let q = raw_q("part-1", "loc-id");
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param("q", &q))
        .and(query_param("fields", FIELDS))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "files": [
                object("id-c", "part-1", "2026-01-02T00:00:00Z", "2026-01-02T00:00:00Z", false),
                object("id-b", "part-1", "2026-01-01T00:00:00Z", "2026-01-01T00:00:00Z", false),
                object("id-a", "part-1", "2026-01-01T00:00:00Z", "2026-01-01T00:00:00Z", false)
            ]
        })))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let name = ObjectName::from_bytes(b"part-1").expect("the name is valid");
    let matches = provider
        .find_by_name(
            &unifs_provider_api::ProviderObjectId::new("loc-id".to_owned()).expect("id"),
            &name,
        )
        .await
        .expect("find succeeds");
    let ids: Vec<String> = matches
        .iter()
        .map(|info| String::from_utf8(info.provider_object_id.clone()).expect("ids are UTF-8"))
        .collect();
    assert_eq!(ids, vec!["id-a", "id-b", "id-c"]);
}

#[tokio::test]
async fn a_trashed_match_is_untrashed_and_included() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_folder(&server, "loc-id").await;
    let q = raw_q("part-1", "loc-id");
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param("q", &q))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "files": [
                object("id-1", "part-1", "2026-01-01T00:00:00Z", "2026-01-01T00:00:00Z", true)
            ]
        })))
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/drive/v3/files/id-1"))
        .and(query_param("fields", FIELDS))
        .respond_with(ResponseTemplate::new(200).set_body_json(object(
            "id-1",
            "part-1",
            "2026-01-01T00:00:00Z",
            "2026-01-01T00:00:00Z",
            false,
        )))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let name = ObjectName::from_bytes(b"part-1").expect("the name is valid");
    let matches = provider
        .find_by_name(
            &unifs_provider_api::ProviderObjectId::new("loc-id".to_owned()).expect("id"),
            &name,
        )
        .await
        .expect("find succeeds");
    assert_eq!(matches.len(), 1);
    let requests = server.received_requests().await.expect("requests are recorded");
    assert_eq!(requests.iter().filter(|request| request.method == "PATCH").count(), 1);
}

#[tokio::test]
async fn no_matches_is_an_empty_sequence() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_folder(&server, "loc-id").await;
    let q = raw_q("missing", "loc-id");
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param("q", &q))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "files": [] })))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let name = ObjectName::from_bytes(b"missing").expect("the name is valid");
    let matches = provider
        .find_by_name(
            &unifs_provider_api::ProviderObjectId::new("loc-id".to_owned()).expect("id"),
            &name,
        )
        .await
        .expect("find succeeds");
    assert!(matches.is_empty());
}

#[tokio::test]
async fn find_follows_page_tokens_and_orders_the_union() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_folder(&server, "loc-id").await;
    let q = raw_q("part-1", "loc-id");
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param("q", &q))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "files": [object("id-2", "part-1", "2026-01-02T00:00:00Z", "2026-01-02T00:00:00Z", false)],
            "nextPageToken": "page-2"
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param("q", &q))
        .and(query_param("pageToken", "page-2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "files": [object("id-1", "part-1", "2026-01-01T00:00:00Z", "2026-01-01T00:00:00Z", false)]
        })))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let name = ObjectName::from_bytes(b"part-1").expect("the name is valid");
    let matches = provider
        .find_by_name(
            &unifs_provider_api::ProviderObjectId::new("loc-id".to_owned()).expect("id"),
            &name,
        )
        .await
        .expect("find succeeds");
    let ids: Vec<String> = matches
        .iter()
        .map(|info| String::from_utf8(info.provider_object_id.clone()).expect("ids are UTF-8"))
        .collect();
    assert_eq!(ids, vec!["id-1", "id-2"]);
}

#[tokio::test]
async fn a_repeated_page_token_is_internal() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    mount_folder(&server, "loc-id").await;
    let q = raw_q("part-1", "loc-id");
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param("q", &q))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "files": [object("id-1", "part-1", "2026-01-01T00:00:00Z", "2026-01-01T00:00:00Z", false)],
            "nextPageToken": "loop"
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param("q", &q))
        .and(query_param("pageToken", "loop"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "files": [object("id-2", "part-1", "2026-01-02T00:00:00Z", "2026-01-02T00:00:00Z", false)],
            "nextPageToken": "loop"
        })))
        .mount(&server)
        .await;

    let provider = restored(&server);
    let name = ObjectName::from_bytes(b"part-1").expect("the name is valid");
    let error = match provider
        .find_by_name(
            &unifs_provider_api::ProviderObjectId::new("loc-id".to_owned()).expect("id"),
            &name,
        )
        .await
    {
        Ok(_) => panic!("a repeated page token must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.internal");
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
    let name = ObjectName::from_bytes(b"part-1").expect("the name is valid");
    let error = match provider
        .find_by_name(
            &unifs_provider_api::ProviderObjectId::new("missing-loc".to_owned()).expect("id"),
            &name,
        )
        .await
    {
        Ok(_) => panic!("unknown location must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.location.not_found");
}

#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::fs;
use std::sync::Arc;

use provider_api::{LocationKind, ProviderFactory, StorageProvider};
use provider_gdrive::{
    q_escape_literal, q_escape_name_eq, CredentialBlob, FolderNames, GDriveConfig, GDriveFactory,
};
use serde_json::json;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const FIELDS: &str = "id,name,mimeType,size,md5Checksum,createdTime,modifiedTime,trashed";
const LIST_FIELDS: &str =
    "nextPageToken,files(id,name,mimeType,size,md5Checksum,createdTime,modifiedTime,trashed)";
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

fn factory_config(root: &str, data: &str) -> GDriveConfig {
    let mut config = GDriveConfig::new("test-client-id", "test-client-secret");
    config.folders = FolderNames {
        root: root.to_owned(),
        data: data.to_owned(),
        vault: "Vault".to_owned(),
        recovery: "Recovery".to_owned(),
    };
    config
}

fn restored(server: &MockServer, config: GDriveConfig) -> Box<dyn StorageProvider> {
    let mut config = config;
    config.api_base_url = server.uri();
    config.token_base_url = server.uri();
    config.consent_base_url = server.uri();
    let factory = GDriveFactory::new(
        config,
        reqwest::Client::new(),
        Arc::new(common::TestClock::new(NOW)),
        common::fixed_rng(23),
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

fn file(id: &str, name: &str, created: &str, trashed: bool) -> serde_json::Value {
    json!({
        "id": id,
        "name": name,
        "mimeType": "application/vnd.google-apps.folder",
        "createdTime": created,
        "modifiedTime": created,
        "trashed": trashed,
        "parents": []
    })
}

fn list_body(files: Vec<serde_json::Value>) -> serde_json::Value {
    json!({ "files": files })
}

async fn mount_list(server: &MockServer, q: &str, body: serde_json::Value, times: Option<u64>) {
    let mock = Mock::given(method("GET"))
        .and(path("/drive/v3/files"))
        .and(query_param("q", q))
        .and(query_param("fields", LIST_FIELDS))
        .respond_with(ResponseTemplate::new(200).set_body_json(body));
    match times {
        Some(times) => mock.up_to_n_times(times).mount(server).await,
        None => mock.mount(server).await,
    }
}

async fn mount_create(server: &MockServer, body: serde_json::Value) {
    Mock::given(method("POST"))
        .and(path("/drive/v3/files"))
        .and(query_param("fields", FIELDS))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

async fn mount_get_file(server: &MockServer, id: &str, body: serde_json::Value) {
    Mock::given(method("GET"))
        .and(path(format!("/drive/v3/files/{id}")))
        .and(query_param("fields", FIELDS))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

#[test]
fn q_string_rows_match_the_fixture() {
    let text = fs::read_to_string("tests/fixtures/q_escape_rows.txt").expect("the fixture exists");
    let mut rows = 0;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.splitn(4, '|').collect();
        let [name, parent, literal, encoded] = parts.as_slice() else {
            panic!("fixture row shape: {line}");
        };
        assert_eq!(&q_escape_literal(name), literal, "row: {line}");
        assert_eq!(&q_escape_name_eq(name, parent), encoded, "row: {line}");
        rows += 1;
    }
    assert_eq!(rows, 4);
}

#[tokio::test]
async fn ensure_location_fetches_timestamps_when_create_omits_them_and_list_lags() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    let root_q = raw_q("Unifs", "root");
    let data_q = raw_q("Data", "root-id");
    mount_list(&server, &root_q, list_body(vec![]), Some(1)).await;
    mount_list(&server, &root_q, list_body(vec![]), Some(1)).await;
    mount_create(
        &server,
        json!({
            "id": "root-id",
            "name": "Unifs",
            "mimeType": "application/vnd.google-apps.folder",
        }),
    )
    .await;
    mount_get_file(
        &server,
        "root-id",
        file("root-id", "Unifs", "2026-01-01T00:00:00Z", false),
    )
    .await;
    mount_list(
        &server,
        &data_q,
        list_body(vec![file("data-id", "Data", "2026-01-02T00:00:00Z", false)]),
        None,
    )
    .await;

    let provider = restored(&server, factory_config("Unifs", "Data"));
    let id = provider.ensure_location(LocationKind::Data).await.expect("ensure succeeds");
    assert_eq!(id.as_str(), "data-id");
}

#[tokio::test]
async fn ensure_location_creates_the_root_and_kind_folders() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    let root_q = raw_q("Unifs", "root");
    let data_q = raw_q("Data", "root-id");
    mount_list(&server, &root_q, list_body(vec![]), Some(1)).await;
    mount_list(
        &server,
        &root_q,
        list_body(vec![file("root-id", "Unifs", "2026-01-01T00:00:00Z", false)]),
        None,
    )
    .await;
    mount_list(&server, &data_q, list_body(vec![]), Some(1)).await;
    mount_list(
        &server,
        &data_q,
        list_body(vec![file("data-id", "Data", "2026-01-02T00:00:00Z", false)]),
        None,
    )
    .await;
    mount_create(&server, file("root-id", "Unifs", "2026-01-01T00:00:00Z", false)).await;
    mount_create(&server, file("data-id", "Data", "2026-01-02T00:00:00Z", false)).await;

    let provider = restored(&server, factory_config("Unifs", "Data"));
    let id = provider.ensure_location(LocationKind::Data).await.expect("ensure succeeds");
    assert_eq!(id.as_str(), "data-id");

    let again = provider.ensure_location(LocationKind::Data).await.expect("ensure succeeds");
    assert_eq!(again.as_str(), "data-id");

    let requests = server.received_requests().await.expect("requests are recorded");
    let creates: Vec<&wiremock::Request> = requests
        .iter()
        .filter(|request| request.method == "POST" && request.url.path() == "/drive/v3/files")
        .collect();
    assert_eq!(creates.len(), 2);
    let bodies: Vec<serde_json::Value> = creates
        .iter()
        .map(|request| serde_json::from_slice(&request.body).expect("the create body is JSON"))
        .collect();
    assert!(bodies.iter().any(|body| body["name"] == "Unifs" && body["parents"][0] == "root"));
    assert!(bodies.iter().any(|body| body["name"] == "Data" && body["parents"][0] == "root-id"));

    for request in requests.iter().filter(|request| request.url.path() == "/drive/v3/files") {
        assert!(
            request.url.query_pairs().any(|(name, _)| name == "fields"),
            "every files call requests explicit fields"
        );
    }
}

#[tokio::test]
async fn vault_and_recovery_use_their_configured_folder_names() {
    let cases = [
        (LocationKind::Vault, "Vault", "vault-id"),
        (LocationKind::Recovery, "Recovery", "recovery-id"),
    ];
    for (kind, name, id) in cases {
        let server = MockServer::start().await;
        mount_token(&server).await;
        let root_q = raw_q("Unifs", "root");
        let kind_q = raw_q(name, "root-id");
        mount_list(
            &server,
            &root_q,
            list_body(vec![file("root-id", "Unifs", "2026-01-01T00:00:00Z", false)]),
            None,
        )
        .await;
        mount_list(
            &server,
            &kind_q,
            list_body(vec![file(id, name, "2026-01-02T00:00:00Z", false)]),
            None,
        )
        .await;

        let provider = restored(&server, factory_config("Unifs", "Data"));
        let location = provider.ensure_location(kind).await.expect("ensure succeeds");
        assert_eq!(location.as_str(), id);
    }
}

#[tokio::test]
async fn duplicate_folders_elect_the_earliest_creation_time() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    let root_q = raw_q("Unifs", "root");
    let data_q = raw_q("Data", "early-root");
    mount_list(
        &server,
        &root_q,
        list_body(vec![
            file("late-root", "Unifs", "2026-02-01T00:00:00Z", false),
            file("early-root", "Unifs", "2026-01-01T00:00:00Z", false),
        ]),
        None,
    )
    .await;
    mount_list(
        &server,
        &data_q,
        list_body(vec![
            file("late-data", "Data", "2026-02-01T00:00:00Z", false),
            file("early-data", "Data", "2026-01-01T00:00:00Z", false),
        ]),
        None,
    )
    .await;

    let provider = restored(&server, factory_config("Unifs", "Data"));
    let id = provider.ensure_location(LocationKind::Data).await.expect("ensure succeeds");
    assert_eq!(id.as_str(), "early-data");

    let requests = server.received_requests().await.expect("requests are recorded");
    assert!(
        requests
            .iter()
            .all(|request| !(request.method == "POST" && request.url.path() == "/drive/v3/files")),
        "losers stay in place"
    );
}

#[tokio::test]
async fn a_trashed_folder_is_untrashed_and_used() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    let root_q = raw_q("Unifs", "root");
    let data_q = raw_q("Data", "root-id");
    mount_list(
        &server,
        &root_q,
        list_body(vec![file("root-id", "Unifs", "2026-01-01T00:00:00Z", true)]),
        None,
    )
    .await;
    mount_list(
        &server,
        &data_q,
        list_body(vec![file("data-id", "Data", "2026-01-02T00:00:00Z", false)]),
        None,
    )
    .await;
    Mock::given(method("PATCH"))
        .and(path("/drive/v3/files/root-id"))
        .and(query_param("fields", FIELDS))
        .respond_with(ResponseTemplate::new(200).set_body_json(file(
            "root-id",
            "Unifs",
            "2026-01-01T00:00:00Z",
            false,
        )))
        .mount(&server)
        .await;

    let provider = restored(&server, factory_config("Unifs", "Data"));
    let id = provider.ensure_location(LocationKind::Data).await.expect("ensure succeeds");
    assert_eq!(id.as_str(), "data-id");

    let requests = server.received_requests().await.expect("requests are recorded");
    let patches: Vec<&wiremock::Request> =
        requests.iter().filter(|request| request.method == "PATCH").collect();
    assert_eq!(patches.len(), 1);
    let body: serde_json::Value =
        serde_json::from_slice(&patches[0].body).expect("the patch body is JSON");
    assert_eq!(body["trashed"], false);
}

#[tokio::test]
async fn a_missing_folder_with_a_single_quote_is_created() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    let root_q = raw_q("O'Brien", "root");
    let data_q = raw_q("Data", "root-id");
    mount_list(&server, &root_q, list_body(vec![]), Some(1)).await;
    mount_list(
        &server,
        &root_q,
        list_body(vec![file("root-id", "O'Brien", "2026-01-01T00:00:00Z", false)]),
        None,
    )
    .await;
    mount_list(
        &server,
        &data_q,
        list_body(vec![file("data-id", "Data", "2026-01-02T00:00:00Z", false)]),
        None,
    )
    .await;
    mount_create(&server, file("root-id", "O'Brien", "2026-01-01T00:00:00Z", false)).await;

    let provider = restored(&server, factory_config("O'Brien", "Data"));
    let id = provider.ensure_location(LocationKind::Data).await.expect("ensure succeeds");
    assert_eq!(id.as_str(), "data-id");
}

#[tokio::test]
async fn a_folder_name_with_a_single_quote_uses_an_escaped_q_literal() {
    let server = MockServer::start().await;
    mount_token(&server).await;
    let root_q = raw_q("O'Brien", "root");
    let data_q = raw_q("O'Brien Data", "root-id");
    mount_list(
        &server,
        &root_q,
        list_body(vec![file("root-id", "O'Brien", "2026-01-01T00:00:00Z", false)]),
        None,
    )
    .await;
    mount_list(
        &server,
        &data_q,
        list_body(vec![file("data-id", "O'Brien Data", "2026-01-02T00:00:00Z", false)]),
        None,
    )
    .await;

    let provider = restored(&server, factory_config("O'Brien", "O'Brien Data"));
    let id = provider.ensure_location(LocationKind::Data).await.expect("ensure succeeds");
    assert_eq!(id.as_str(), "data-id");
}

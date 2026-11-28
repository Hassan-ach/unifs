#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::sync::Arc;

use unifs_provider_api::{validate_credentials, ProviderChecksumAlg, ProviderFactory, ProviderId};
use unifs_provider_gdrive::{CredentialBlob, GDriveFactory, GDRIVE_PIECE_ALIGNMENT};
use wiremock::MockServer;

fn factory(server: &MockServer) -> GDriveFactory {
    GDriveFactory::new(
        common::config(&server.uri()),
        reqwest::Client::new(),
        Arc::new(common::stepped_clock()),
        common::fixed_rng(7),
    )
}

fn valid_blob() -> Vec<u8> {
    CredentialBlob::encode_refresh_token("refresh-token-v1")
        .expect("the blob encodes")
        .bytes()
        .to_vec()
}

#[tokio::test]
async fn identify_returns_gdrive() {
    let server = MockServer::start().await;
    let factory = factory(&server);
    assert_eq!(factory.identify(), ProviderId::Gdrive);
}

#[tokio::test]
async fn restore_builds_a_provider_and_reports_drive_capabilities_without_network() {
    let server = MockServer::start().await;
    let factory = factory(&server);

    let provider = factory.restore(&valid_blob()).expect("a valid blob restores");
    assert_send_sync(&provider);

    let capabilities = provider.capabilities().expect("capabilities are constant");
    assert_eq!(capabilities.piece_alignment, GDRIVE_PIECE_ALIGNMENT);
    assert_eq!(capabilities.checksum_algorithm, ProviderChecksumAlg::Md5);
    assert!(capabilities.range_reads);

    server.verify().await;
    let requests = server.received_requests().await.expect("the server records requests");
    assert!(requests.is_empty(), "restore and capabilities make no network call");
}

#[tokio::test]
async fn restore_reports_credential_length_codes() {
    let server = MockServer::start().await;
    let factory = factory(&server);

    assert_eq!(
        factory.restore(&[]).err().map(|error| error.code().to_owned()),
        Some("provider.credentials.empty".to_owned())
    );
    assert_eq!(validate_credentials(&[]).expect_err("empty").code(), "provider.credentials.empty");

    let oversized = vec![1_u8; 4097];
    assert_eq!(
        factory.restore(&oversized).err().map(|error| error.code().to_owned()),
        Some("provider.credentials.too_long".to_owned())
    );
}

#[tokio::test]
async fn restore_rejects_a_legal_length_blob_it_cannot_read() {
    let server = MockServer::start().await;
    let factory = factory(&server);
    let error = match factory.restore(&[1_u8]) {
        Ok(_) => panic!("unreadable blob must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.credentials.rejected");
}

fn assert_send_sync<T: Send + Sync>(_: &T) {}

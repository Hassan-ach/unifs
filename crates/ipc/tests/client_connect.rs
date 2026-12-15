#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use ipc::{Client, IpcdError};

#[tokio::test]
async fn client_connect_authenticates_with_valid_token() {
    let (socket, server_handle) = common::spawn_server(Some("secret".to_owned())).await;

    let client = Client::connect(&socket, Some("secret")).await.expect("connect");
    drop(client);
    server_handle.abort();
    let _ = std::fs::remove_file(&socket);
}

#[tokio::test]
async fn client_connect_rejects_auth_when_no_token_configured() {
    let (socket, server_handle) = common::spawn_server(None).await;

    let result = Client::connect(&socket, Some("any-token")).await;
    server_handle.abort();
    let _ = std::fs::remove_file(&socket);

    let err = match result {
        Err(e) => e,
        Ok(_) => panic!("expected auth failure when no token configured"),
    };
    match err {
        IpcdError::Protocol(message) => {
            assert!(
                message.contains("authentication failed"),
                "unexpected message: {message}"
            );
        }
        other => panic!("expected protocol error, got {other:?}"),
    }
}

#[tokio::test]
async fn client_connect_rejects_invalid_token() {
    let (socket, server_handle) = common::spawn_server(Some("secret".to_owned())).await;

    let result = Client::connect(&socket, Some("wrong")).await;
    server_handle.abort();
    let _ = std::fs::remove_file(&socket);

    let err = match result {
        Err(e) => e,
        Ok(_) => panic!("expected auth failure"),
    };
    match err {
        IpcdError::Protocol(message) => {
            assert!(message.contains("authentication failed"), "unexpected message: {message}");
        }
        other => panic!("expected protocol error, got {other:?}"),
    }
}

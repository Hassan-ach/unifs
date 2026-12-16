#![allow(clippy::expect_used, clippy::panic)]

mod common;

use ipc::Client;

#[tokio::test]
async fn client_connect_opens_session_without_auth() {
    let (socket, _app, server_handle) = common::spawn_server().await;

    let client = Client::connect(&socket).await.expect("connect");
    drop(client);
    server_handle.abort();
    let _ = std::fs::remove_file(&socket);
}

#![allow(clippy::expect_used, clippy::panic)]

mod common;

use app::UnifsAppBuilder;
use ipc::{Client, TcpServer};
use protocol::{Query, QueryReply, QueryResult, SessionState};

#[tokio::test]
async fn client_connect_opens_session_without_auth() {
    let (socket, _app, server_handle) = common::spawn_server().await;

    let client = Client::connect(&socket).await.expect("connect");
    drop(client);
    server_handle.abort();
    let _ = std::fs::remove_file(&socket);
}

#[tokio::test]
async fn tcp_server_accepts_websocket_connection_and_serves_query() {
    let app =
        UnifsAppBuilder::in_memory().with_bus_capacity(16, 16, 16).build().expect("build test app");
    let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("probe port");
    let addr = probe.local_addr().expect("probe addr");
    drop(probe);

    let server = TcpServer::bind(app.handle(), addr, 1).await.expect("bind tcp server");
    assert_eq!(server.addr(), addr);
    let server_handle = tokio::spawn(async move {
        let _ = server.run().await;
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    let client = Client::connect_tcp(addr).await.expect("connect tcp");
    let reply = client
        .handle()
        .query(Query::GetSessionState)
        .expect("query")
        .reply_receiver()
        .recv()
        .await
        .expect("reply");
    assert!(matches!(
        reply,
        QueryReply::Ok(QueryResult::SessionState(report)) if report.state == SessionState::NoVault
    ));

    drop(client);
    server_handle.abort();
}

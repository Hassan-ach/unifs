#![allow(clippy::expect_used, clippy::panic)]

mod common;

use std::net::SocketAddr;

use app::UnifsAppBuilder;
use ipc::{Client, TcpServer};
use protocol::{Query, QueryReply, QueryResult, SessionState};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::Error;
use tokio_tungstenite::WebSocketStream;

async fn spawn_tcp_server(
    allowed_origins: Vec<String>,
) -> (SocketAddr, app::UnifsApp, tokio::task::JoinHandle<()>) {
    let app =
        UnifsAppBuilder::in_memory().with_bus_capacity(16, 16, 16).build().expect("build test app");
    let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("probe port");
    let addr = probe.local_addr().expect("probe addr");
    drop(probe);

    let server =
        TcpServer::bind(app.handle(), addr, 4, allowed_origins).await.expect("bind tcp server");
    assert_eq!(server.addr(), addr);
    let server_handle = tokio::spawn(async move {
        let _ = server.run().await;
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    (addr, app, server_handle)
}

async fn connect_with_origin(
    addr: SocketAddr,
    origin: Option<&str>,
) -> Result<WebSocketStream<TcpStream>, Error> {
    let mut request = format!("ws://{addr}").into_client_request().expect("client request");
    if let Some(origin) = origin {
        request.headers_mut().insert("origin", origin.parse().expect("origin header"));
    }
    let stream = TcpStream::connect(addr).await.expect("connect tcp");
    tokio_tungstenite::client_async(request, stream).await.map(|(ws, _)| ws)
}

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
    let (addr, _app, server_handle) = spawn_tcp_server(Vec::new()).await;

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

#[tokio::test]
async fn tcp_server_accepts_handshake_without_origin() {
    let (addr, _app, server_handle) = spawn_tcp_server(Vec::new()).await;

    let ws = connect_with_origin(addr, None).await;
    assert!(ws.is_ok(), "a client without an Origin header must be accepted: {ws:?}");

    server_handle.abort();
}

#[tokio::test]
async fn tcp_server_rejects_disallowed_origin() {
    let (addr, _app, server_handle) =
        spawn_tcp_server(vec!["http://allowed.example".to_owned()]).await;

    let error = connect_with_origin(addr, Some("http://disallowed.example"))
        .await
        .expect_err("a browser origin outside the allowlist must be rejected");
    match error {
        Error::Http(response) => assert_eq!(response.status(), StatusCode::FORBIDDEN),
        other => panic!("expected an HTTP rejection, got {other:?}"),
    }

    server_handle.abort();
}

#[tokio::test]
async fn tcp_server_accepts_allowed_origin() {
    let (addr, _app, server_handle) =
        spawn_tcp_server(vec!["http://allowed.example".to_owned()]).await;

    let ws = connect_with_origin(addr, Some("http://allowed.example")).await;
    assert!(ws.is_ok(), "an allowlisted Origin must be accepted: {ws:?}");

    server_handle.abort();
}

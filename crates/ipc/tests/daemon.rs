#![allow(clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use futures_util::{SinkExt, StreamExt};
use ipc::{open_websocket, Server};
use protocol::{Query, UiToCore, WireEnvelope};
use tokio::net::UnixStream;
use tokio_tungstenite::{tungstenite::Message, WebSocketStream};

use app::UnifsAppBuilder;

static SOCKET_SEQ: AtomicU64 = AtomicU64::new(0);

type Ws = WebSocketStream<UnixStream>;

async fn build_test_app() -> app::UnifsApp {
    UnifsAppBuilder::in_memory().with_bus_capacity(128, 128, 512).build().expect("build test app")
}

fn next_socket() -> PathBuf {
    let n = SOCKET_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("unifs-daemon-{}-{n}.sock", std::process::id()))
}

async fn spawn_server(app: app::UnifsApp) -> (PathBuf, app::UnifsApp, tokio::task::JoinHandle<()>) {
    let path = next_socket();
    let server = Server::bind(app.handle(), path.clone(), 64).expect("bind");
    let handle = tokio::spawn(async move {
        match server.run().await {
            Ok(()) => {}
            Err(e) => panic!("server error: {e}"),
        }
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    (path, app, handle)
}

async fn connect_ws(path: &PathBuf) -> Ws {
    open_websocket(path).await.expect("websocket")
}

async fn send_recv_text(ws: &mut Ws, text: &str) -> String {
    ws.send(Message::Text(text.to_owned())).await.expect("send websocket message");
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(text))) => return text,
            Some(Ok(Message::Close(_))) => panic!("websocket closed"),
            Some(Err(e)) => panic!("websocket error: {e}"),
            None => panic!("websocket stream ended"),
            _ => continue,
        }
    }
}

fn ping_envelope() -> String {
    serde_json::to_string(&WireEnvelope::new(UiToCore::Ping)).expect("serialize ping")
}

fn session_state_envelope() -> String {
    serde_json::to_string(&WireEnvelope::new(UiToCore::Query {
        correlation: 1,
        query: Query::GetSessionState,
    }))
    .expect("serialize query")
}

fn list_accounts_envelope() -> String {
    serde_json::to_string(&WireEnvelope::new(UiToCore::Query {
        correlation: 2,
        query: Query::ListAccounts,
    }))
    .expect("serialize query")
}

#[tokio::test]
async fn ping_returns_pong_without_auth() {
    let app = build_test_app().await;
    let (socket, _app, server_handle) = spawn_server(app).await;
    let mut ws = connect_ws(&socket).await;

    let ping_json = ping_envelope();
    let response = send_recv_text(&mut ws, &ping_json).await;
    let envelope: WireEnvelope<protocol::CoreToUi> =
        serde_json::from_str(&response).expect("deserialize response");
    assert!(matches!(envelope.body, protocol::CoreToUi::Pong));

    server_handle.abort();
    let _ = std::fs::remove_file(&socket);
}

#[tokio::test]
async fn get_session_state() {
    let app = build_test_app().await;
    let (socket, _app, server_handle) = spawn_server(app).await;
    let mut ws = connect_ws(&socket).await;

    let query_json = session_state_envelope();
    let response = send_recv_text(&mut ws, &query_json).await;
    let envelope: WireEnvelope<protocol::CoreToUi> =
        serde_json::from_str(&response).expect("deserialize response");

    match envelope.body {
        protocol::CoreToUi::QueryReply { correlation, reply } => {
            assert_eq!(correlation, 1);
            assert!(matches!(reply, protocol::QueryReply::Ok(_)));
        }
        other => panic!("expected QueryReply, got {:?}", other),
    }

    server_handle.abort();
    let _ = std::fs::remove_file(&socket);
}

#[tokio::test]
async fn list_accounts() {
    let app = build_test_app().await;
    let (socket, _app, server_handle) = spawn_server(app).await;
    let mut ws = connect_ws(&socket).await;

    let query_json = list_accounts_envelope();
    let response = send_recv_text(&mut ws, &query_json).await;
    let envelope: WireEnvelope<protocol::CoreToUi> =
        serde_json::from_str(&response).expect("deserialize response");

    match envelope.body {
        protocol::CoreToUi::QueryReply { correlation, reply } => {
            assert_eq!(correlation, 2);
            match reply {
                protocol::QueryReply::Ok(protocol::QueryResult::Accounts(accounts)) => {
                    assert!(accounts.accounts.is_empty());
                }
                _ => panic!("expected Accounts result"),
            }
        }
        other => panic!("expected QueryReply, got {:?}", other),
    }

    server_handle.abort();
    let _ = std::fs::remove_file(&socket);
}

#[tokio::test]
async fn legacy_auth_envelope_still_returns_pong() {
    let app = build_test_app().await;
    let (socket, _app, server_handle) = spawn_server(app).await;
    let mut ws = connect_ws(&socket).await;

    let auth_json =
        serde_json::to_string(&WireEnvelope::new(UiToCore::Auth { token: "ignored".to_owned() }))
            .expect("serialize auth");
    let response = send_recv_text(&mut ws, &auth_json).await;
    let envelope: WireEnvelope<protocol::CoreToUi> =
        serde_json::from_str(&response).expect("deserialize auth response");
    assert!(matches!(envelope.body, protocol::CoreToUi::Pong));

    server_handle.abort();
    let _ = std::fs::remove_file(&socket);
}

#[tokio::test]
async fn websocket_close_frame_closes_connection() {
    let app = build_test_app().await;
    let (socket, _app, server_handle) = spawn_server(app).await;
    let mut ws = connect_ws(&socket).await;

    ws.send(Message::Close(None)).await.expect("send close frame");
    let msg = ws.next().await;
    assert!(
        matches!(msg, Some(Ok(Message::Close(_))) | None | Some(Err(_))),
        "expected close frame, stream end, or read error, got {msg:?}"
    );

    server_handle.abort();
    let _ = server_handle.await;
    let _ = std::fs::remove_file(&socket);
}

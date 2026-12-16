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
    std::env::temp_dir().join(format!("unifs-dtest-{}-{n}.sock", std::process::id()))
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

fn auth_envelope(token: &str) -> String {
    serde_json::to_string(&WireEnvelope::new(UiToCore::Auth { token: token.to_owned() }))
        .expect("serialize auth")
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

async fn authenticate(ws: &mut Ws, token: &str) {
    let auth_json = auth_envelope(token);
    let response = send_recv_text(ws, &auth_json).await;
    let envelope: WireEnvelope<protocol::CoreToUi> =
        serde_json::from_str(&response).expect("deserialize auth response");
    assert!(
        matches!(envelope.body, protocol::CoreToUi::Pong),
        "auth should return Pong, got {:?}",
        envelope.body
    );
}

#[tokio::test]
async fn daemon_ping_returns_pong() {
    let app = build_test_app().await;
    let path = next_socket();
    let handle = app.handle();
    let server =
        Server::bind(handle, path.clone(), 64, Some("test-token".to_owned())).expect("bind");
    let server_handle = tokio::spawn(async move {
        let _ = server.run().await;
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    let mut ws = connect_ws(&path).await;
    authenticate(&mut ws, "test-token").await;

    let ping_json = ping_envelope();
    let response = send_recv_text(&mut ws, &ping_json).await;
    let envelope: WireEnvelope<protocol::CoreToUi> =
        serde_json::from_str(&response).expect("deserialize response");
    assert!(matches!(envelope.body, protocol::CoreToUi::Pong));

    server_handle.abort();
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn daemon_get_session_state() {
    let app = build_test_app().await;
    let path = next_socket();
    let handle = app.handle();
    let server =
        Server::bind(handle, path.clone(), 64, Some("test-token".to_owned())).expect("bind");
    let server_handle = tokio::spawn(async move {
        let _ = server.run().await;
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    let mut ws = connect_ws(&path).await;
    authenticate(&mut ws, "test-token").await;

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
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn daemon_rejects_wrong_token() {
    let app = build_test_app().await;
    let path = next_socket();
    let handle = app.handle();
    let server =
        Server::bind(handle, path.clone(), 64, Some("test-token".to_owned())).expect("bind");
    let server_handle = tokio::spawn(async move {
        let _ = server.run().await;
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    let mut ws = connect_ws(&path).await;
    let auth_json = auth_envelope("wrong-token");
    let response = send_recv_text(&mut ws, &auth_json).await;
    let envelope: WireEnvelope<protocol::CoreToUi> =
        serde_json::from_str(&response).expect("deserialize auth response");
    assert!(
        matches!(envelope.body, protocol::CoreToUi::Error { .. }),
        "wrong token should be rejected, got {:?}",
        envelope.body
    );

    server_handle.abort();
    let _ = std::fs::remove_file(&path);
}

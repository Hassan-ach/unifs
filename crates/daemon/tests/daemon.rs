#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::SocketAddr;
use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use ipc::Server;
use protocol::{Query, UiToCore, WireEnvelope};
use tokio_tungstenite::{connect_async, tungstenite::Message};

use app::{SystemBrowser, SystemClock, SystemFiles, SystemRng, UnifsAppBuilder};
use credstore::MemoryCredStore;
use support::{AppConfig, Clock};
use tokio::net::TcpListener;

fn test_config() -> AppConfig {
    AppConfig::defaults()
}

async fn build_test_app() -> app::UnifsApp {
    let credstore = Arc::new(MemoryCredStore::new());
    let builder = UnifsAppBuilder::new()
        .with_config(test_config())
        .with_database_path(None)
        .with_clock(Arc::new(SystemClock) as Arc<dyn Clock>)
        .with_rng(Box::new(SystemRng))
        .with_credstore(credstore)
        .with_files(Arc::new(SystemFiles) as Arc<dyn app::LocalFiles>)
        .with_browser(Arc::new(SystemBrowser::new()) as Arc<dyn app::Browser>)
        .with_bus_capacity(128, 128, 512);
    builder.build().expect("build test app")
}

async fn connect_ws(
    addr: SocketAddr,
) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
    let (ws, _) = connect_async(format!("ws://{addr}")).await.expect("connect websocket");
    ws
}

async fn send_recv_text(
    ws: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    text: &str,
) -> String {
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

/// Helper: authenticate then return the connected WS stream.
async fn authenticate(
    ws: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    token: &str,
) {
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
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind tcp listener");
    let addr = listener.local_addr().expect("local addr");

    let server = Server::new(app, listener, 64);
    let server_handle = tokio::spawn(async move {
        let _ = server.run().await;
    });

    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let mut ws = connect_ws(addr).await;

    // Auth first (no UNIFS_DAEMON_TOKEN set, so any token is accepted).
    authenticate(&mut ws, "test-token").await;

    let ping_json = ping_envelope();
    let response = send_recv_text(&mut ws, &ping_json).await;
    let envelope: WireEnvelope<protocol::CoreToUi> =
        serde_json::from_str(&response).expect("deserialize response");
    assert!(matches!(envelope.body, protocol::CoreToUi::Pong));

    server_handle.abort();
}

#[tokio::test]
async fn daemon_get_session_state() {
    let app = build_test_app().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind tcp listener");
    let addr = listener.local_addr().expect("local addr");

    let server = Server::new(app, listener, 64);
    let server_handle = tokio::spawn(async move {
        let _ = server.run().await;
    });

    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let mut ws = connect_ws(addr).await;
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
}

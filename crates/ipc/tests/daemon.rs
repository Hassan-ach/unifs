#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::SocketAddr;
use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use ipc::Server;
use protocol::{Query, UiToCore, WireEnvelope};
use tokio_tungstenite::{connect_async, MaybeTlsStream, tungstenite::Message};

use app::{UnifsAppBuilder, SystemBrowser, SystemClock, SystemFiles, SystemRng};
use credstore::MemoryCredStore;
use support::{AppConfig, Clock};

fn test_config() -> AppConfig {
    AppConfig::defaults()
}

async fn build_test_app() -> app::UnifsApp {
    let config = test_config();
    let credstore = Arc::new(MemoryCredStore::new());
    let builder = UnifsAppBuilder::new()
        .with_config(config)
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
) -> tokio_tungstenite::WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>> {
    let (ws, _) = connect_async(format!("ws://{addr}"))
        .await
        .expect("connect websocket");
    ws
}

async fn send_recv_text(
    ws: &mut tokio_tungstenite::WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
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
async fn ping_returns_pong() {
    let app = build_test_app().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind tcp listener");
    let addr = listener.local_addr().expect("local addr");

    let server = Server::new(app, listener);
    let server_handle = tokio::spawn(async move {
        match server.run().await {
            Ok(()) => {}
            Err(e) => panic!("server error: {e}"),
        }
    });

    // Give the server a moment to start
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let mut ws = connect_ws(addr).await;

    // Send Ping, expect Pong
    let ping_json = ping_envelope();
    let response = send_recv_text(&mut ws, &ping_json).await;
    let envelope: WireEnvelope<protocol::CoreToUi> =
        serde_json::from_str(&response).expect("deserialize response");
    assert!(matches!(envelope.body, protocol::CoreToUi::Pong));

    server_handle.abort();
}

#[tokio::test]
async fn get_session_state_returns_locked() {
    let app = build_test_app().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind tcp listener");
    let addr = listener.local_addr().expect("local addr");

    let server = Server::new(app, listener);
    let server_handle = tokio::spawn(async move {
        match server.run().await {
            Ok(()) => {}
            Err(e) => panic!("server error: {e}"),
        }
    });

    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let mut ws = connect_ws(addr).await;

    // Send GetSessionState query
    let query_json = session_state_envelope();
    let response = send_recv_text(&mut ws, &query_json).await;
    let envelope: WireEnvelope<protocol::CoreToUi> =
        serde_json::from_str(&response).expect("deserialize response");

    match envelope.body {
        protocol::CoreToUi::QueryReply { correlation, reply } => {
            assert_eq!(correlation, 1);
            assert!(matches!(reply, protocol::QueryReply::Ok(_)));
        }
        _ => panic!("expected QueryReply, got {:?}", envelope.body),
    }

    server_handle.abort();
}

#[tokio::test]
async fn list_accounts_returns_empty() {
    let app = build_test_app().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind tcp listener");
    let addr = listener.local_addr().expect("local addr");

    let server = Server::new(app, listener);
    let server_handle = tokio::spawn(async move {
        match server.run().await {
            Ok(()) => {}
            Err(e) => panic!("server error: {e}"),
        }
    });

    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let mut ws = connect_ws(addr).await;

    // Send ListAccounts query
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
        _ => panic!("expected QueryReply, got {:?}", envelope.body),
    }

    server_handle.abort();
}

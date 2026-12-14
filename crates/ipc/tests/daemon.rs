#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::SocketAddr;
use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use ipc::{client_config, server_config, Server};
use protocol::{Query, UiToCore, WireEnvelope};
use tokio_tungstenite::{
    connect_async_tls_with_config, tungstenite::Message, Connector, MaybeTlsStream,
};

use app::{SystemBrowser, SystemClock, SystemFiles, SystemRng, UnifsAppBuilder};
use credstore::MemoryCredStore;
use support::{AppConfig, Clock};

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
) -> tokio_tungstenite::WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>> {
    let client_config = client_config().expect("client config");
    let connector = Connector::Rustls(client_config);
    let (ws, _) = connect_async_tls_with_config(
        format!("wss://localhost:{}", addr.port()),
        None,
        false,
        Some(connector),
    )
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

fn list_accounts_envelope() -> String {
    serde_json::to_string(&WireEnvelope::new(UiToCore::Query {
        correlation: 2,
        query: Query::ListAccounts,
    }))
    .expect("serialize query")
}

async fn authenticate(
    ws: &mut tokio_tungstenite::WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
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
async fn unauthenticated_ping_is_rejected() {
    let app = build_test_app().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind tcp listener");
    let addr = listener.local_addr().expect("local addr");

    let server =
        Server::new(app, listener, 64, None).with_tls(server_config().expect("tls config"));
    let server_handle = tokio::spawn(async move {
        match server.run().await {
            Ok(()) => {}
            Err(e) => panic!("server error: {e}"),
        }
    });

    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let mut ws = connect_ws(addr).await;

    let ping_json = ping_envelope();
    let response = send_recv_text(&mut ws, &ping_json).await;
    let envelope: WireEnvelope<protocol::CoreToUi> =
        serde_json::from_str(&response).expect("deserialize response");
    match envelope.body {
        protocol::CoreToUi::Error { message } => {
            assert!(message.contains("authentication"), "expected auth error, got: {message}");
        }
        other => panic!("expected error, got {:?}", other),
    }

    server_handle.abort();
}

#[tokio::test]
async fn authenticated_ping_returns_pong() {
    let app = build_test_app().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind tcp listener");
    let addr = listener.local_addr().expect("local addr");

    let server =
        Server::new(app, listener, 64, None).with_tls(server_config().expect("tls config"));
    let server_handle = tokio::spawn(async move {
        match server.run().await {
            Ok(()) => {}
            Err(e) => panic!("server error: {e}"),
        }
    });

    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let mut ws = connect_ws(addr).await;

    authenticate(&mut ws, "test-token").await;

    let ping_json = ping_envelope();
    let response = send_recv_text(&mut ws, &ping_json).await;
    let envelope: WireEnvelope<protocol::CoreToUi> =
        serde_json::from_str(&response).expect("deserialize response");
    assert!(matches!(envelope.body, protocol::CoreToUi::Pong));

    server_handle.abort();
}

#[tokio::test]
async fn authenticated_get_session_state() {
    let app = build_test_app().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind tcp listener");
    let addr = listener.local_addr().expect("local addr");

    let server =
        Server::new(app, listener, 64, None).with_tls(server_config().expect("tls config"));
    let server_handle = tokio::spawn(async move {
        match server.run().await {
            Ok(()) => {}
            Err(e) => panic!("server error: {e}"),
        }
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

#[tokio::test]
async fn authenticated_list_accounts() {
    let app = build_test_app().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind tcp listener");
    let addr = listener.local_addr().expect("local addr");

    let server =
        Server::new(app, listener, 64, None).with_tls(server_config().expect("tls config"));
    let server_handle = tokio::spawn(async move {
        match server.run().await {
            Ok(()) => {}
            Err(e) => panic!("server error: {e}"),
        }
    });

    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let mut ws = connect_ws(addr).await;
    authenticate(&mut ws, "test-token").await;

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
}

#[tokio::test]
async fn invalid_auth_token_is_rejected() {
    let app = build_test_app().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind tcp listener");
    let addr = listener.local_addr().expect("local addr");

    let server = Server::new(app, listener, 64, Some("correct-token".to_owned()))
        .with_tls(server_config().expect("tls config"));
    let server_handle = tokio::spawn(async move {
        match server.run().await {
            Ok(()) => {}
            Err(e) => panic!("server error: {e}"),
        }
    });

    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let mut ws = connect_ws(addr).await;

    let auth_json = auth_envelope("wrong-token");
    let response = send_recv_text(&mut ws, &auth_json).await;
    let envelope: WireEnvelope<protocol::CoreToUi> =
        serde_json::from_str(&response).expect("deserialize auth response");
    match envelope.body {
        protocol::CoreToUi::Error { message } => {
            assert!(
                message.contains("authentication failed"),
                "expected auth failure error, got: {message}"
            );
        }
        other => panic!("expected error, got {:?}", other),
    }

    server_handle.abort();
}

#[tokio::test]
async fn websocket_close_frame_closes_connection() {
    let app = build_test_app().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind tcp listener");
    let addr = listener.local_addr().expect("local addr");

    let server =
        Server::new(app, listener, 64, None).with_tls(server_config().expect("tls config"));
    let server_handle = tokio::spawn(async move {
        let _ = server.run().await;
    });

    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let mut ws = connect_ws(addr).await;
    authenticate(&mut ws, "test-token").await;

    ws.send(Message::Close(None)).await.expect("send close frame");
    let msg = ws.next().await;
    assert!(
        matches!(msg, Some(Ok(Message::Close(_))) | None | Some(Err(_))),
        "expected close frame, stream end, or read error, got {msg:?}"
    );

    server_handle.abort();
    let _ = server_handle.await;
}

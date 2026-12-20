#![allow(clippy::expect_used, clippy::panic)]

mod common;

use futures_util::{SinkExt, StreamExt};
use ipc::open_websocket;
use protocol::{CoreToUi, UiToCore, WireEnvelope};
use tokio::net::UnixStream;
use tokio_tungstenite::{tungstenite::Message, WebSocketStream};

type Ws = WebSocketStream<UnixStream>;

async fn next_text(ws: &mut Ws) -> String {
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(text))) => return text,
            Some(Ok(Message::Close(_))) => panic!("connection closed without an error reply"),
            Some(Err(error)) => panic!("websocket error: {error}"),
            None => panic!("connection ended without an error reply"),
            _ => continue,
        }
    }
}

#[tokio::test]
async fn rejects_a_mismatched_wire_version() {
    let (socket, _app, server_handle) = common::spawn_server().await;
    let mut ws = open_websocket(&socket).await.expect("websocket");

    let json = serde_json::to_string(&WireEnvelope { version: 99, body: UiToCore::Ping })
        .expect("serialize");
    ws.send(Message::Text(json)).await.expect("send");

    let response = next_text(&mut ws).await;
    let envelope: WireEnvelope<CoreToUi> =
        serde_json::from_str(&response).expect("deserialize response");
    match envelope.body {
        CoreToUi::Error { .. } => {}
        CoreToUi::Pong => panic!("a mismatched wire version must not be answered with a pong"),
        other => panic!("expected an error reply, got {other:?}"),
    }

    server_handle.abort();
    let _ = std::fs::remove_file(&socket);
}

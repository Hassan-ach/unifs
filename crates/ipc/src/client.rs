use std::net::SocketAddr;

use futures_util::{SinkExt, StreamExt};
use protocol::{CoreToUi, UiToCore, WireEnvelope};
use tokio_tungstenite::{
    connect_async_tls_with_config, tungstenite::Message, Connector, MaybeTlsStream,
    WebSocketStream,
};

use crate::error::IpcdError;
use crate::framing::{deserialize_core_to_ui, serialize};
use crate::tls::client_config;

pub struct Client {
    _ws: WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
}

impl Client {
    pub async fn connect(addr: SocketAddr, token: Option<&str>) -> Result<Self, IpcdError> {
        let tls = client_config()?;
        let connector = Connector::Rustls(tls);
        let url = format!("wss://127.0.0.1:{}", addr.port());
        let (mut ws, _) =
            connect_async_tls_with_config(&url, None, false, Some(connector)).await?;

        if let Some(token) = token {
            let outbound =
                serialize(&WireEnvelope::new(UiToCore::Auth { token: token.to_owned() }))?;
            ws.send(Message::Text(outbound)).await?;
            wait_for_pong(&mut ws).await?;
        }

        Ok(Self { _ws: ws })
    }
}

async fn wait_for_pong(
    ws: &mut WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
) -> Result<(), IpcdError> {
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(text))) => {
                let envelope = deserialize_core_to_ui(&text)?;
                match envelope.body {
                    CoreToUi::Pong => return Ok(()),
                    CoreToUi::Error { message } => return Err(IpcdError::Protocol(message)),
                    _ => {}
                }
            }
            Some(Ok(Message::Close(_))) => return Err(IpcdError::ClientDisconnected),
            Some(Err(e)) => return Err(IpcdError::WebSocket(e)),
            None => return Err(IpcdError::ClientDisconnected),
            _ => {}
        }
    }
}
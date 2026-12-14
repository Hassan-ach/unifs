use std::io;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum IpcdError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),

    #[error("WebSocket error: {0}")]
    WebSocket(#[from] tokio_tungstenite::tungstenite::Error),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("protocol error: {0}")]
    Protocol(String),

    #[error("app error: {0}")]
    App(String),

    #[error("channel closed")]
    ChannelClosed,

    #[error("client disconnected")]
    ClientDisconnected,

    #[error("invalid message format")]
    InvalidMessage,

    #[error("TLS error: {0}")]
    Tls(String),
}

impl IpcdError {
    pub fn client_message(&self) -> String {
        match self {
            Self::Io(_) => "server I/O error".to_owned(),
            Self::WebSocket(_) => "connection error".to_owned(),
            Self::Serialization(_) => "invalid message format".to_owned(),
            Self::Protocol(msg) => msg.clone(),
            Self::App(msg) => msg.clone(),
            Self::ChannelClosed => "service channel closed".to_owned(),
            Self::ClientDisconnected => "client disconnected".to_owned(),
            Self::InvalidMessage => "invalid message format".to_owned(),
            Self::Tls(_) => "TLS error".to_owned(),
        }
    }
}

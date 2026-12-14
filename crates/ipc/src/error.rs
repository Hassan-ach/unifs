use std::fmt;
use std::io;

use thiserror::Error;

/// Errors produced by the IPC daemon transport layer.
#[derive(Debug, Error)]
pub enum IpcdError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),

    #[error("WebSocket error: {0}")]
    WebSocket(#[from] tokio_tungstenite::tungstenite::Error),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("protocol error: {0}")]
    Protocol(#[from] protocol::ProtocolError),

    #[error("app error: {0}")]
    App(#[from] app::AppError),

    #[error("channel closed")]
    ChannelClosed,

    #[error("client disconnected")]
    ClientDisconnected,

    #[error("invalid message format")]
    InvalidMessage,
}

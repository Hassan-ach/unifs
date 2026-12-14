//! Error types for the IPC daemon transport layer.

use std::io;

use thiserror::Error;

/// Errors produced by the IPC daemon transport layer.
#[derive(Debug, Error)]
pub enum IpcdError {
    /// An I/O error occurred (e.g. socket or file operation).
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),

    /// A WebSocket protocol or transport error occurred.
    #[error("WebSocket error: {0}")]
    WebSocket(#[from] tokio_tungstenite::tungstenite::Error),

    /// JSON serialization or deserialization failed.
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    /// A protocol-level error occurred (e.g. bus full, stream closed).
    #[error("protocol error: {0}")]
    Protocol(#[from] protocol::ProtocolError),

    /// An application-level error from [`crate::app`].
    #[error("app error: {0}")]
    App(#[from] app::AppError),

    /// A communication channel was closed.
    #[error("channel closed")]
    ChannelClosed,

    /// A client disconnected unexpectedly.
    #[error("client disconnected")]
    ClientDisconnected,

    /// The received message did not match the expected wire format.
    #[error("invalid message format")]
    InvalidMessage,
}

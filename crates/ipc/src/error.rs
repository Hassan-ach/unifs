//! Error types for the IPC daemon transport layer.
//!
//! All error variants are safe to expose to clients — none contain
//! sensitive internal state. Use [`IpcdError::client_message`] to get a
//! client-safe string representation.

use std::io;

use thiserror::Error;

/// Errors produced by the IPC daemon transport layer.
///
/// All variants are designed to be safe for client-facing error messages.
/// Avoid adding variants that wrap internal error types with `#[from]`
/// unless the wrapped error's `Display` implementation is safe to show
/// to clients (no stack traces, no secrets, no internal paths).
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
    Protocol(String),

    /// An application-level error from [`crate::app`].
    #[error("app error: {0}")]
    App(String),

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

impl IpcdError {
    /// Returns a client-safe error message with no internal details.
    ///
    /// Internal error variants (`Io`, `WebSocket`, `Serialization`) are
    /// genericized so they don't leak system information to clients.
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
        }
    }
}

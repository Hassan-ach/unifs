#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
#![warn(missing_docs)]

//! IPC transport layer for the Unifs daemon.
//!
//! Provides a WebSocket/TCP server that owns an [`UnifsApp`] and serves
//! [`UiToCore`]/[`CoreToUi`] messages over JSON-framed WebSocket connections.
//! Multiple clients can connect simultaneously; global events are broadcast
//! to every connected client.

pub mod connection;
pub mod error;
pub mod framing;
pub mod server;

pub use error::IpcdError;
pub use server::Server;

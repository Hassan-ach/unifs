#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod client;
pub mod connection;
pub mod error;
pub mod framing;
pub mod server;
pub mod socket;

pub use client::{open_websocket, Client};
pub use error::IpcdError;
pub use server::Server;
pub use socket::{bind_listener, default_socket_path};

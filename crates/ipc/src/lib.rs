#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

#[cfg(not(target_arch = "wasm32"))]
mod accept;

pub mod connection;
pub mod error;
pub mod framing;

#[cfg(not(target_arch = "wasm32"))]
pub mod client;

#[cfg(not(target_arch = "wasm32"))]
pub mod server;

#[cfg(not(target_arch = "wasm32"))]
pub mod socket;

#[cfg(not(target_arch = "wasm32"))]
pub mod tcp_server;

#[cfg(target_arch = "wasm32")]
pub mod browser_client;

pub use error::IpcdError;

#[cfg(not(target_arch = "wasm32"))]
pub use client::{open_websocket, Client};

#[cfg(not(target_arch = "wasm32"))]
pub use server::Server;

#[cfg(not(target_arch = "wasm32"))]
pub use socket::{bind_listener, default_socket_path};

#[cfg(not(target_arch = "wasm32"))]
pub use tcp_server::TcpServer;

#[cfg(target_arch = "wasm32")]
pub use browser_client::BrowserClient;

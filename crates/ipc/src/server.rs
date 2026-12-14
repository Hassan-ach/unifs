//! IPC daemon server.
//!
//! The [`Server`] owns an [`UnifsApp`], listens for WebSocket connections,
//! and serves [`UiToCore`]/[`CoreToUi`] messages to each connected client.

use std::net::SocketAddr;

use tokio::net::TcpListener;
use tokio_tungstenite::accept_async;

use app::UnifsApp;

use crate::connection::ClientConnection;
use crate::error::IpcdError;

/// IPC daemon server.
///
/// Owns an [`UnifsApp`], listens for WebSocket connections, and serves
/// [`UiToCore`]/[`CoreToUi`] messages to each connected client. Global events
/// are polled from the [`CoreHandle`] by each client's background poller and
/// forwarded over the WebSocket.
pub struct Server {
    app: UnifsApp,
    listener: TcpListener,
}

impl Server {
    /// Create a new server that owns `app` and listens on `listener`.
    pub fn new(app: UnifsApp, listener: TcpListener) -> Self {
        Self { app, listener }
    }

    /// The local socket address the server is bound to.
    pub fn local_addr(&self) -> Result<SocketAddr, std::io::Error> {
        self.listener.local_addr()
    }

    /// Run the server forever.
    ///
    /// Accepts TCP connections, performs the WebSocket handshake, and spawns
    /// a [`ClientConnection`] for each client. Each client connection polls
    /// the [`CoreHandle`] independently for global events.
    pub async fn run(self) -> Result<(), IpcdError> {
        let _addr = self.local_addr()?;

        // Accept loop.
        loop {
            let (stream, peer_addr) = self.listener.accept().await?;
            let handle = self.app.handle();

            tokio::spawn(async move {
                match accept_async(stream).await {
                    Ok(ws) => {
                        let (conn, _poller) = ClientConnection::new(ws, handle);
                        if let Err(e) = conn.run().await {
                            tracing::warn!(
                                peer = %peer_addr,
                                "client connection error: {e}"
                            );
                        }
                    }
                    Err(e) => {
                        tracing::warn!(
                            peer = %peer_addr,
                            "websocket handshake failed: {e}"
                        );
                    }
                }
            });
        }
    }
}

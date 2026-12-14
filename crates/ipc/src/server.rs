//! IPC daemon server.
//!
//! The [`Server`] owns an [`UnifsApp`], listens for WebSocket connections,
//! and serves [`UiToCore`]/[`CoreToUi`] messages to each connected client.
//! Global events are polled from the [`CoreHandle`] by each client's
//! background poller and forwarded over the WebSocket.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;

use tokio::net::TcpListener;
use tokio::sync::Mutex;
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
///
/// Security:
///   - Connection count is capped (default 64) to prevent connection-flood DoS.
///   - Each client must authenticate before sending commands.
pub struct Server {
    app: UnifsApp,
    listener: TcpListener,
    max_connections: usize,
    active_connections: Arc<Mutex<HashSet<uuid::Uuid>>>,
}

impl Server {
    /// Create a new server that owns `app` and listens on `listener`.
    ///
    /// `max_connections` limits the number of concurrent client connections
    /// to prevent connection-flood denial of service.
    pub fn new(app: UnifsApp, listener: TcpListener, max_connections: usize) -> Self {
        Self {
            app,
            listener,
            max_connections,
            active_connections: Arc::new(Mutex::new(HashSet::new())),
        }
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
        let addr = self.local_addr()?;
        tracing::info!(
            addr = %addr,
            max_connections = self.max_connections,
            "ipc server accepting connections"
        );

        let active_connections = self.active_connections;

        // Accept loop.
        loop {
            let (stream, peer_addr) = self.listener.accept().await?;
            let handle = self.app.handle();
            let active_connections = Arc::clone(&active_connections);
            let max_connections = self.max_connections;

            tracing::debug!(peer = %peer_addr, "new tcp connection accepted");

            tokio::spawn(async move {
                // Enforce connection limit before doing the WebSocket handshake.
                let mut active = active_connections.lock().await;
                if active.len() >= max_connections {
                    tracing::warn!(
                        peer = %peer_addr,
                        active = active.len(),
                        max = max_connections,
                        "connection limit reached, rejecting"
                    );
                    return;
                }
                let connection_id = uuid::Uuid::new_v4();
                active.insert(connection_id);
                drop(active);

                // Remove connection from the set when the task completes.
                let _guard = ConnectionGuard {
                    active_connections,
                    connection_id,
                };

                match accept_async(stream).await {
                    Ok(ws) => {
                        tracing::debug!(peer = %peer_addr, "websocket handshake complete");
                        let (conn, _poller) = ClientConnection::new(ws, handle);
                        if let Err(e) = conn.run().await {
                            tracing::warn!(
                                peer = %peer_addr,
                                "client connection error: {e}"
                            );
                        } else {
                            tracing::debug!(peer = %peer_addr, "client connection closed");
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

/// Tracks an active connection and removes it from the set on drop.
struct ConnectionGuard {
    active_connections: Arc<Mutex<HashSet<uuid::Uuid>>>,
    connection_id: uuid::Uuid,
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        // Best-effort removal; if the mutex is poisoned, ignore.
        if let Ok(mut active) = self.active_connections.try_lock() {
            active.remove(&self.connection_id);
        }
    }
}

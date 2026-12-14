use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;

use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio_tungstenite::accept_async;

use app::UnifsApp;

use crate::connection::ClientConnection;
use crate::error::IpcdError;

pub struct Server {
    app: UnifsApp,
    listener: TcpListener,
    max_connections: usize,
    active_connections: Arc<Mutex<HashSet<uuid::Uuid>>>,
    expected_token: Option<String>,
}

impl Server {
    pub fn new(
        app: UnifsApp,
        listener: TcpListener,
        max_connections: usize,
        expected_token: Option<String>,
    ) -> Self {
        Self {
            app,
            listener,
            max_connections,
            active_connections: Arc::new(Mutex::new(HashSet::new())),
            expected_token,
        }
    }

    pub fn local_addr(&self) -> Result<SocketAddr, std::io::Error> {
        self.listener.local_addr()
    }

    pub async fn run(self) -> Result<(), IpcdError> {
        let addr = self.local_addr()?;
        tracing::info!(
            addr = %addr,
            max_connections = self.max_connections,
            "ipc server accepting connections"
        );

        let active_connections = self.active_connections;

        loop {
            let (stream, peer_addr) = self.listener.accept().await?;
            let handle = self.app.handle();
            let active_connections = Arc::clone(&active_connections);
            let max_connections = self.max_connections;
            let expected_token = self.expected_token.clone();

            tracing::debug!(peer = %peer_addr, "new tcp connection accepted");

            tokio::spawn(async move {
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

                let _guard = ConnectionGuard { active_connections, connection_id };

                match accept_async(stream).await {
                    Ok(ws) => {
                        tracing::debug!(peer = %peer_addr, "websocket handshake complete");
                        let (conn, _poller) =
                            ClientConnection::new(ws, handle, expected_token.clone());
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

struct ConnectionGuard {
    active_connections: Arc<Mutex<HashSet<uuid::Uuid>>>,
    connection_id: uuid::Uuid,
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        let mut retries = 0;
        loop {
            match self.active_connections.try_lock() {
                Ok(mut active) => {
                    active.remove(&self.connection_id);
                    return;
                }
                Err(_) => {
                    retries += 1;
                    if retries >= 50 {
                        tracing::warn!(
                            connection_id = %self.connection_id,
                            "could not remove connection id from active set under contention"
                        );
                        return;
                    }
                    std::thread::yield_now();
                }
            }
        }
    }
}

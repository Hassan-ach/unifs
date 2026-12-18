use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;

use protocol::CoreHandle;
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio_tungstenite::accept_async_with_config;

use crate::connection::{serve_connection, websocket_config, ConnectionGuard};
use crate::error::IpcdError;

pub struct TcpServer {
    handle: CoreHandle,
    listener: TcpListener,
    addr: SocketAddr,
    max_connections: usize,
    active_connections: Arc<Mutex<HashSet<uuid::Uuid>>>,
}

impl TcpServer {
    pub async fn bind(
        handle: CoreHandle,
        addr: SocketAddr,
        max_connections: usize,
    ) -> Result<Self, IpcdError> {
        let listener = TcpListener::bind(addr).await?;
        Ok(Self {
            handle,
            listener,
            addr,
            max_connections,
            active_connections: Arc::new(Mutex::new(HashSet::new())),
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub async fn run(self) -> Result<(), IpcdError> {
        tracing::info!(addr = %self.addr, max_connections = self.max_connections, "tcp ws server accepting connections");

        let active_connections = self.active_connections;
        let handle = self.handle;

        loop {
            let (stream, peer) = self.listener.accept().await?;
            let handle = handle.clone();
            let active_connections = Arc::clone(&active_connections);
            let max_connections = self.max_connections;

            tracing::debug!(peer = %peer, "new tcp connection accepted");

            tokio::spawn(async move {
                let mut active = active_connections.lock().await;
                if active.len() >= max_connections {
                    tracing::warn!(peer = %peer, active = active.len(), max = max_connections, "connection limit reached, rejecting");
                    return;
                }
                let connection_id = uuid::Uuid::new_v4();
                active.insert(connection_id);
                drop(active);

                let _guard = ConnectionGuard { active_connections, connection_id };

                let result: Result<(), IpcdError> = async {
                    let ws = accept_async_with_config(stream, Some(websocket_config())).await?;
                    serve_connection(ws, handle).await
                }
                .await;

                match result {
                    Ok(()) => tracing::debug!(peer = %peer, "tcp client connection closed"),
                    Err(e) => tracing::warn!(peer = %peer, "tcp client connection error: {e}"),
                }
            });
        }
    }
}

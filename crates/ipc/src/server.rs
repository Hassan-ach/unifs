use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;

use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio_tungstenite::accept_async;

use app::UnifsApp;

use crate::connection::{serve_connection, ConnectionGuard};
use crate::error::IpcdError;

pub struct Server {
    app: UnifsApp,
    listener: TcpListener,
    max_connections: usize,
    active_connections: Arc<Mutex<HashSet<uuid::Uuid>>>,
    expected_token: Option<String>,
    tls_config: Option<Arc<rustls::server::ServerConfig>>,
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
            tls_config: None,
        }
    }

    /// Require TLS for incoming connections using the provided config.
    pub fn with_tls(mut self, config: Arc<rustls::server::ServerConfig>) -> Self {
        self.tls_config = Some(config);
        self
    }

    pub fn local_addr(&self) -> Result<SocketAddr, std::io::Error> {
        self.listener.local_addr()
    }

    pub async fn run(self) -> Result<(), IpcdError> {
        let addr = self.local_addr()?;
        tracing::info!(
            addr = %addr,
            max_connections = self.max_connections,
            tls = self.tls_config.is_some(),
            "ipc server accepting connections"
        );

        let active_connections = self.active_connections;

        loop {
            let (stream, peer_addr) = self.listener.accept().await?;
            let handle = self.app.handle();
            let active_connections = Arc::clone(&active_connections);
            let max_connections = self.max_connections;
            let expected_token = self.expected_token.clone();
            let tls_config = self.tls_config.clone();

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

                let result: Result<(), IpcdError> = async {
                    if let Some(config) = &tls_config {
                        let tls_stream =
                            tokio_rustls::TlsAcceptor::from(config.clone()).accept(stream).await?;
                        let ws = accept_async(tls_stream).await?;
                        serve_connection(ws, handle, expected_token.clone(), peer_addr).await
                    } else {
                        match accept_async(stream).await {
                            Ok(ws) => {
                                serve_connection(ws, handle, expected_token.clone(), peer_addr)
                                    .await
                            }
                            Err(e) => Err(e.into()),
                        }
                    }
                }
                .await;

                match result {
                    Ok(()) => tracing::debug!(peer = %peer_addr, "client connection closed"),
                    Err(e) => tracing::warn!(peer = %peer_addr, "client connection error: {e}"),
                }
            });
        }
    }
}

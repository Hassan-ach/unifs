use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::net::UnixListener;
use tokio::sync::Mutex;
use tokio_tungstenite::accept_async;

use app::UnifsApp;

use crate::connection::{serve_connection, ConnectionGuard};
use crate::error::IpcdError;

pub struct Server {
    app: UnifsApp,
    listener: UnixListener,
    socket_path: PathBuf,
    max_connections: usize,
    active_connections: Arc<Mutex<HashSet<uuid::Uuid>>>,
    expected_token: Option<String>,
}

impl Server {
    pub fn new(
        app: UnifsApp,
        listener: UnixListener,
        socket_path: PathBuf,
        max_connections: usize,
        expected_token: Option<String>,
    ) -> Self {
        Self {
            app,
            listener,
            socket_path,
            max_connections,
            active_connections: Arc::new(Mutex::new(HashSet::new())),
            expected_token,
        }
    }

    pub fn bind(
        app: UnifsApp,
        socket_path: impl Into<PathBuf>,
        max_connections: usize,
        expected_token: Option<String>,
    ) -> Result<Self, IpcdError> {
        let socket_path = socket_path.into();
        let listener = crate::bind_listener(&socket_path)?;
        Ok(Self::new(app, listener, socket_path, max_connections, expected_token))
    }

    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    pub async fn run(self) -> Result<(), IpcdError> {
        tracing::info!(
            socket = %self.socket_path.display(),
            max_connections = self.max_connections,
            "ipc server accepting connections"
        );

        let active_connections = self.active_connections;
        let socket_path = self.socket_path;

        loop {
            let (stream, _) = self.listener.accept().await?;
            let handle = self.app.handle();
            let active_connections = Arc::clone(&active_connections);
            let max_connections = self.max_connections;
            let expected_token = self.expected_token.clone();
            let peer = socket_path.display().to_string();

            tracing::debug!(peer = %peer, "new unix connection accepted");

            tokio::spawn(async move {
                let mut active = active_connections.lock().await;
                if active.len() >= max_connections {
                    tracing::warn!(
                        peer = %peer,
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
                    let ws = accept_async(stream).await?;
                    serve_connection(ws, handle, expected_token.clone()).await
                }
                .await;

                match result {
                    Ok(()) => tracing::debug!(peer = %peer, "client connection closed"),
                    Err(e) => tracing::warn!(peer = %peer, "client connection error: {e}"),
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use app::UnifsAppBuilder;

    fn test_app() -> UnifsApp {
        UnifsAppBuilder::in_memory().with_bus_capacity(16, 16, 16).build().expect("build test app")
    }

    fn test_socket() -> PathBuf {
        std::env::temp_dir().join(format!("unifs-server-{}.sock", uuid::Uuid::new_v4()))
    }

    #[tokio::test]
    async fn server_new_stores_socket_path_and_token() {
        let app = test_app();
        let path = test_socket();
        let server = Server::bind(app, path.clone(), 32, Some("token".to_owned())).expect("bind");
        assert_eq!(server.max_connections, 32);
        assert_eq!(server.expected_token, Some("token".to_owned()));
        assert_eq!(server.socket_path(), path.as_path());
        let _ = std::fs::remove_file(&path);
    }
}

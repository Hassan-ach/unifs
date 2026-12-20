use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use protocol::CoreHandle;
use tokio::net::UnixListener;
use tokio::sync::Mutex;
use tokio_tungstenite::accept_async_with_config;

use crate::accept::{classify_accept_error, AcceptAction, ACCEPT_BACKOFF};
use crate::connection::{serve_connection, websocket_config, ConnectionGuard};
use crate::error::IpcdError;

pub struct Server {
    handle: CoreHandle,
    listener: UnixListener,
    socket_path: PathBuf,
    max_connections: usize,
    active_connections: Arc<Mutex<HashSet<uuid::Uuid>>>,
}

impl Server {
    pub fn new(
        handle: CoreHandle,
        listener: UnixListener,
        socket_path: PathBuf,
        max_connections: usize,
    ) -> Self {
        Self {
            handle,
            listener,
            socket_path,
            max_connections,
            active_connections: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    pub fn bind(
        handle: CoreHandle,
        socket_path: impl Into<PathBuf>,
        max_connections: usize,
    ) -> Result<Self, IpcdError> {
        let socket_path = socket_path.into();
        let listener = crate::bind_listener(&socket_path)?;
        Ok(Self::new(handle, listener, socket_path, max_connections))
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
        let handle = self.handle;

        loop {
            let (stream, _) = match self.listener.accept().await {
                Ok(accepted) => accepted,
                Err(error) => match classify_accept_error(&error) {
                    AcceptAction::Retry => continue,
                    AcceptAction::BackOff => {
                        tracing::warn!(error = %error, "accept failed, backing off before retrying");
                        tokio::time::sleep(ACCEPT_BACKOFF).await;
                        continue;
                    }
                    AcceptAction::Fatal => {
                        tracing::error!(
                            socket = %socket_path.display(),
                            error = %error,
                            "unix ipc accept failed"
                        );
                        return Err(error.into());
                    }
                },
            };
            let handle = handle.clone();
            let active_connections = Arc::clone(&active_connections);
            let max_connections = self.max_connections;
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
                    let ws = accept_async_with_config(stream, Some(websocket_config())).await?;
                    serve_connection(ws, handle).await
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
mod tests;

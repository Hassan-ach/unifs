use std::net::SocketAddr;

use futures_util::stream::StreamExt;
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;

use app::UnifsApp;
use protocol::CoreHandle;

use crate::connection::ClientConnection;
use crate::error::IpcdError;

/// IPC daemon server.
///
/// Owns an [`UnifsApp`], listens for WebSocket connections, and serves
/// [`UiToCore`]/[`CoreToUi`] messages to each connected client. Global events
/// are polled from the [`CoreHandle`] and forwarded to each client.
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
    pub async fn run(mut self) -> Result<(), IpcdError> {
        let addr = self.local_addr()?;

        // Accept loop.
        loop {
            let (stream, peer_addr) = self.listener.accept().await?;
            let handle = self.app.handle();

            tokio::spawn(async move {
                match accept_async(stream).await {
                    Ok(ws) => {
                        let (conn, _poller) = ClientConnection::new(ws, handle);
                        let _ = conn.run().await;
                    }
                    Err(_) => {}
                }
            });
        }
    }
}

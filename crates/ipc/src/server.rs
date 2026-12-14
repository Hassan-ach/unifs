use std::net::SocketAddr;
use std::time::Duration;

use async_broadcast::{Receiver as EventReceiver, Sender as EventSender};
use futures_util::sink::SinkExt;
use futures_util::stream::StreamExt;
use tokio::net::TcpListener;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;

use app::UnifsApp;
use protocol::{CoreHandle, CoreToUi, GlobalEvent};

use crate::connection::ClientConnection;
use crate::error::IpcdError;
use crate::framing;

/// IPC daemon server.
///
/// Owns an [`UnifsApp`], listens for WebSocket connections, and serves
/// [`UiToCore`]/[`CoreToUi`] messages to each connected client. Global events
/// are broadcast to every connected client.
pub struct Server {
    app: UnifsApp,
    event_sender: EventSender<GlobalEvent>,
    addr: SocketAddr,
}

impl Server {
    /// Create a new server that owns `app` and listens on `addr`.
    pub fn new(app: UnifsApp, addr: SocketAddr) -> Self {
        let (event_sender, _) = async_broadcast::broadcast(512);
        Self {
            app,
            event_sender,
            addr,
        }
    }

    /// Run the server forever.
    ///
    /// Accepts TCP connections, performs the WebSocket handshake, and spawns
    /// a [`ClientConnection`] for each client. Also spawns a background task
    /// that polls the [`CoreHandle`] for global events and broadcasts them to
    /// all connected clients.
    pub async fn run(mut self) -> Result<(), IpcdError> {
        let listener = TcpListener::bind(self.addr).await?;
        tracing::info!(addr = %self.addr, "ipc server listening");

        // Split the app into its handle for dispatching and event polling.
        let handle = self.app.handle();

        // Spawn the event poller: reads global events from CoreHandle and
        // broadcasts them to every connected client.
        let event_sender = self.event_sender.clone();
        tokio::spawn(async move {
            Self::poll_events(handle, event_sender).await;
        });

        // Accept loop.
        loop {
            let (stream, peer_addr) = listener.accept().await?;
            let handle = self.app.handle();
            let event_receiver = self.event_sender.new_receiver();
            tracing::debug!(peer = %peer_addr, "new client connected");

            tokio::spawn(async move {
                match accept_async(stream).await {
                    Ok(ws) => {
                        let conn = ClientConnection::new(ws, handle, event_receiver);
                        if let Err(e) = conn.run().await {
                            tracing::warn!(peer = %peer_addr, "client connection error: {e}");
                        }
                    }
                    Err(e) => {
                        tracing::warn!(peer = %peer_addr, "websocket handshake failed: {e}");
                    }
                }
            });
        }
    }

    /// Poll the CoreHandle for global events and broadcast them.
    async fn poll_events(mut handle: CoreHandle, sender: EventSender<GlobalEvent>) {
        loop {
            match handle.try_next_event() {
                Ok(Some(event)) => {
                    let _ = sender.try_broadcast(event);
                }
                Ok(None) => {
                    // No events available; sleep briefly to avoid busy-waiting.
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Err(_) => {
                    // Event stream closed; stop polling.
                    return;
                }
            }
        }
    }
}

//! Per-client WebSocket connection handling for the IPC daemon.
//!
//! Each connected client gets a [`ClientConnection`] that reads [`UiToCore`]
//! messages from the WebSocket, dispatches them through the [`CoreHandle`],
//! and writes [`CoreToUi`] responses back. A background poller task forwards
//! global events from the [`CoreHandle`] to the client.

use async_channel::{Receiver, bounded};
use futures_util::sink::SinkExt;
use futures_util::stream::{SplitSink, SplitStream, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

use protocol::{
    CommandHandle, CoreHandle, CoreToUi, ProtocolError, QueryHandle, UiToCore,
};
use types::RequestId;

use crate::error::IpcdError;
use crate::framing::{deserialize_ui_to_core, serialize};
use protocol::WireEnvelope;

/// One client connection to the IPC daemon.
///
/// Reads [`UiToCore`] messages from the WebSocket, dispatches them through
/// the [`CoreHandle`], and writes [`CoreToUi`] responses back. Global events
/// are polled from the [`CoreHandle`] by a background task and forwarded to
/// the client over the WebSocket.
pub struct ClientConnection {
    ws_tx: SplitSink<WebSocketStream<TcpStream>, Message>,
    ws_rx: SplitStream<WebSocketStream<TcpStream>>,
    handle: CoreHandle,
    event_rx: Receiver<CoreToUi>,
}

impl ClientConnection {
    /// Create a new client connection from an already-upgraded WebSocket stream.
    ///
    /// Returns the connection and a background [`tokio::task::JoinHandle`]
    /// that polls the [`CoreHandle`] for global events and forwards them to
    /// this client's event channel.
    pub fn new(
        ws: WebSocketStream<TcpStream>,
        handle: CoreHandle,
    ) -> (Self, tokio::task::JoinHandle<()>) {
        let (ws_tx, ws_rx) = ws.split();
        let (event_tx, event_rx) = bounded(256);

        // Spawn a task that polls the CoreHandle for global events and
        // forwards them to this client's event channel. This is the sole
        // consumer of the handle's event stream, so there is no race with
        // drain_global_events (which has been removed).
        let mut event_handle = handle.clone();
        let event_tx_poller = event_tx.clone();
        let poller = tokio::spawn(async move {
            loop {
                match event_handle.try_next_event() {
                    Ok(Some(event)) => {
                        let _ = event_tx_poller.try_send(CoreToUi::GlobalEvent(event));
                    }
                    Ok(None) => {
                        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    }
                    Err(_) => {
                        return;
                    }
                }
            }
        });

        let conn = Self {
            ws_tx,
            ws_rx,
            handle,
            event_rx,
        };
        (conn, poller)
    }

    /// Run the connection loop until the client disconnects.
    pub async fn run(mut self) -> Result<(), IpcdError> {
        loop {
            tokio::select! {
                // Read inbound messages from the WebSocket.
                msg = self.ws_rx.next() => {
                    match msg {
                        Some(Ok(Message::Text(text))) => {
                            let envelope = deserialize_ui_to_core(&text)?;
                            let responses = self.dispatch(envelope.body).await?;
                            for response in responses {
                                let json = serialize(&WireEnvelope::new(response))?;
                                self.ws_tx.send(Message::Text(json)).await.map_err(IpcdError::WebSocket)?;
                            }
                        }
                        Some(Ok(Message::Close(_))) => return Ok(()),
                        Some(Err(e)) => return Err(IpcdError::WebSocket(e.into())),
                        None => return Ok(()),
                        _ => {}
                    }
                }
                // Forward global events to the client.
                event = self.event_rx.recv() => {
                    match event {
                        Ok(event) => {
                            let json = serialize(&WireEnvelope::new(event))?;
                            self.ws_tx.send(Message::Text(json)).await.map_err(IpcdError::WebSocket)?;
                        }
                        Err(_) => return Ok(()),
                    }
                }
            }
        }
    }

    /// Dispatch a single inbound [`UiToCore`] message into zero or more
    /// [`CoreToUi`] responses.
    ///
    /// Global events are not drained here — they are delivered exclusively
    /// by the background poller task via [`Self::event_rx`]. This avoids a
    /// race between two consumers of the same [`CoreHandle`] event stream.
    async fn dispatch(&mut self, message: UiToCore) -> Result<Vec<CoreToUi>, IpcdError> {
        let outbound = match message {
            UiToCore::Ping => vec![CoreToUi::Pong],
            UiToCore::Query { correlation, query } => {
                match self.handle.query(query) {
                    Ok(query_handle) => self.finish_query(correlation, query_handle).await?,
                    Err(error) => vec![Self::error(error)],
                }
            }
            UiToCore::Submit { envelope, .. } => {
                let request_id = envelope.request_id();
                match self.handle.submit(envelope) {
                    Ok(command_handle) => {
                        self.collect_request_events(request_id, command_handle).await?
                    }
                    Err(error) => vec![Self::error(error)],
                }
            }
        };
        Ok(outbound)
    }

    async fn finish_query(
        &self,
        correlation: u64,
        query_handle: QueryHandle,
    ) -> Result<Vec<CoreToUi>, IpcdError> {
        match query_handle.reply_receiver().recv().await {
            Ok(reply) => Ok(vec![CoreToUi::QueryReply { correlation, reply }]),
            Err(_) => Ok(vec![Self::error(ProtocolError::QueryStreamClosed)]),
        }
    }

    async fn collect_request_events(
        &self,
        request_id: RequestId,
        command_handle: CommandHandle,
    ) -> Result<Vec<CoreToUi>, IpcdError> {
        let mut outbound = Vec::new();
        let receiver = command_handle.event_receiver();
        loop {
            let event = match receiver.recv().await {
                Ok(event) => event,
                Err(_) => {
                    outbound.push(Self::error(ProtocolError::RequestStreamClosed));
                    return Ok(outbound);
                }
            };
            let terminal = event.is_terminal();
            outbound.push(CoreToUi::RequestEvent { request_id, event });
            if terminal {
                return Ok(outbound);
            }
        }
    }

    fn error(error: ProtocolError) -> CoreToUi {
        CoreToUi::Error { message: error.to_string() }
    }
}

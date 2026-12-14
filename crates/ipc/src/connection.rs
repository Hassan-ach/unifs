//! Per-client WebSocket connection handling for the IPC daemon.
//!
//! Each connected client gets a [`ClientConnection`] that reads [`UiToCore`]
//! messages from the WebSocket, dispatches them through the [`CoreHandle`],
//! and writes [`CoreToUi`] responses back. A background poller task forwards
//! global events from the [`CoreHandle`] to the client.
//!
//! Security:
//!   - Incoming messages are size-capped (1 MiB) to prevent memory exhaustion.
//!   - Error messages sent to clients are sanitized — no internal details leak.
//!   - All logging uses structured fields with correlation IDs for tracing.

use std::env;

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
use uuid::Uuid;

use crate::error::IpcdError;
use crate::framing::{deserialize_ui_to_core, serialize};
use protocol::WireEnvelope;

/// Maximum size of a single WebSocket text message (1 MiB).
const MAX_MESSAGE_SIZE: usize = 1_048_576;

/// One client connection to the IPC daemon.
///
/// Reads [`UiToCore`] messages from the WebSocket, dispatches them through
/// the [`CoreHandle`], and writes [`CoreToUi`] responses back. Global events
/// are polled from the [`CoreHandle`] by a background task and forwarded to
/// the client over the WebSocket.
///
/// Security:
///   - Clients must authenticate with [`UiToCore::Auth`] before any other
///     command is accepted. Unauthenticated commands are rejected with an
///     error and the connection is terminated.
///   - Incoming messages are size-capped (1 MiB) to prevent memory exhaustion.
///   - Error messages sent to clients are sanitized — no internal details leak.
///   - All logging uses structured fields with correlation IDs for tracing.
pub struct ClientConnection {
    ws_tx: SplitSink<WebSocketStream<TcpStream>, Message>,
    ws_rx: SplitStream<WebSocketStream<TcpStream>>,
    handle: CoreHandle,
    event_rx: Receiver<CoreToUi>,
    correlation_id: Uuid,
    authenticated: bool,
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
        let correlation_id = Uuid::new_v4();
        let (ws_tx, ws_rx) = ws.split();
        let (event_tx, event_rx) = bounded(256);

        // Spawn a task that polls the CoreHandle for global events and
        // forwards them to this client's event channel. This is the sole
        // consumer of the handle's event stream, so there is no race with
        // drain_global_events (which has been removed).
        //
        // The poller uses an idle sleep to avoid busy-waiting. With no
        // events it wakes every 50ms — acceptable for a small number of
        // clients but should be revisited if client count grows.
        let mut event_handle = handle.clone();
        let event_tx_poller = event_tx.clone();
        let poller_correlation = correlation_id;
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
                        tracing::debug!(
                            correlation = %poller_correlation,
                            "event stream closed, poller exiting"
                        );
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
            correlation_id,
            authenticated: false,
        };
        (conn, poller)
    }

    /// Run the connection loop until the client disconnects.
    ///
    /// Every inbound message is logged at `debug` with its correlation ID.
    /// Outbound responses and global events are logged at `trace`.
    /// Errors are logged at `warn` or `error` depending on severity.
    pub async fn run(mut self) -> Result<(), IpcdError> {
        tracing::info!(
            correlation = %self.correlation_id,
            "client connection started"
        );

        loop {
            tokio::select! {
                // Read inbound messages from the WebSocket.
                msg = self.ws_rx.next() => {
                    match msg {
                        Some(Ok(Message::Text(text))) => {
                            if text.len() > MAX_MESSAGE_SIZE {
                                tracing::warn!(
                                    correlation = %self.correlation_id,
                                    message_size = text.len(),
                                    max_size = MAX_MESSAGE_SIZE,
                                    "message exceeds size limit, rejecting"
                                );
                                let error = IpcdError::InvalidMessage;
                                let json = serialize(&WireEnvelope::new(
                                    CoreToUi::Error { message: error.client_message() }
                                )).unwrap_or_else(|_| "{}".to_owned());
                                let _ = self.ws_tx.send(Message::Text(json)).await;
                                return Err(error);
                            }

                            tracing::debug!(
                                correlation = %self.correlation_id,
                                message_size = text.len(),
                                "received client message"
                            );

                            let envelope = match deserialize_ui_to_core(&text) {
                                Ok(envelope) => envelope,
                                Err(e) => {
                                    tracing::warn!(
                                        correlation = %self.correlation_id,
                                        error = %e,
                                        "failed to deserialize inbound message"
                                    );
                                    let error = IpcdError::Serialization(e);
                                    let json = serialize(&WireEnvelope::new(
                                        CoreToUi::Error { message: error.client_message() }
                                    )).unwrap_or_else(|_| "{}".to_owned());
                                    let _ = self.ws_tx.send(Message::Text(json)).await;
                                    return Err(error);
                                }
                            };

                            match self.dispatch(envelope.body).await {
                                Ok(responses) => {
                                    for response in responses {
                                        let json = serialize(&WireEnvelope::new(response))?;
                                        tracing::trace!(
                                            correlation = %self.correlation_id,
                                            response = ?json,
                                            "sending response to client"
                                        );
                                        self.ws_tx.send(Message::Text(json)).await
                                            .map_err(IpcdError::WebSocket)?;
                                    }
                                }
                                Err(e) => {
                                    tracing::error!(
                                        correlation = %self.correlation_id,
                                        error = %e,
                                        "dispatch error"
                                    );
                                    let json = serialize(&WireEnvelope::new(
                                        CoreToUi::Error { message: e.client_message() }
                                    )).unwrap_or_else(|_| "{}".to_owned());
                                    let _ = self.ws_tx.send(Message::Text(json)).await;
                                    return Err(e);
                                }
                            }
                        }
                        Some(Ok(Message::Close(_))) => {
                            tracing::info!(
                                correlation = %self.correlation_id,
                                "client sent close frame"
                            );
                            return Ok(());
                        }
                        Some(Err(e)) => {
                            tracing::warn!(
                                correlation = %self.correlation_id,
                                error = %e,
                                "websocket read error"
                            );
                            return Err(IpcdError::WebSocket(e.into()));
                        }
                        None => {
                            tracing::info!(
                                correlation = %self.correlation_id,
                                "websocket stream ended"
                            );
                            return Ok(());
                        }
                        _ => {}
                    }
                }
                // Forward global events to the client.
                event = self.event_rx.recv() => {
                    match event {
                        Ok(event) => {
                            let json = serialize(&WireEnvelope::new(event))?;
                            tracing::trace!(
                                correlation = %self.correlation_id,
                                event = ?json,
                                "forwarding global event to client"
                            );
                            self.ws_tx.send(Message::Text(json)).await
                                .map_err(IpcdError::WebSocket)?;
                        }
                        Err(_) => {
                            tracing::debug!(
                                correlation = %self.correlation_id,
                                "event receiver closed"
                            );
                            return Ok(());
                        }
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
    ///
    /// Authentication is enforced: `UiToCore::Auth` is always allowed, but
    /// any other variant requires `self.authenticated == true`. Unauthenticated
    /// commands are rejected and the connection is terminated.
    async fn dispatch(&mut self, message: UiToCore) -> Result<Vec<CoreToUi>, IpcdError> {
        match message {
            UiToCore::Auth { token } => {
                return self.handle_auth(token).await;
            }
            UiToCore::Ping | UiToCore::Query { .. } | UiToCore::Submit { .. } => {
                if !self.authenticated {
                    tracing::warn!(
                        correlation = %self.correlation_id,
                        "unauthenticated command rejected"
                    );
                    return Err(IpcdError::Protocol(
                        "authentication required".to_owned(),
                    ));
                }
            }
        }

        let outbound = match message {
            UiToCore::Ping => {
                tracing::trace!(correlation = %self.correlation_id, "handling ping");
                vec![CoreToUi::Pong]
            }
            UiToCore::Query { correlation, query } => {
                tracing::debug!(
                    correlation = %self.correlation_id,
                    query_correlation = correlation,
                    query = ?query,
                    "handling query"
                );
                match self.handle.query(query) {
                    Ok(query_handle) => self.finish_query(correlation, query_handle).await?,
                    Err(error) => {
                        tracing::warn!(
                            correlation = %self.correlation_id,
                            query_correlation = correlation,
                            error = %error,
                            "query submission failed"
                        );
                        vec![Self::error(error)]
                    }
                }
            }
            UiToCore::Submit { envelope, .. } => {
                let request_id = envelope.request_id();
                tracing::debug!(
                    correlation = %self.correlation_id,
                    request_id = %request_id,
                    "handling command submission"
                );
                match self.handle.submit(envelope) {
                    Ok(command_handle) => {
                        self.collect_request_events(request_id, command_handle).await?
                    }
                    Err(error) => {
                        tracing::warn!(
                            correlation = %self.correlation_id,
                            request_id = %request_id,
                            error = %error,
                            "command submission failed"
                        );
                        vec![Self::error(error)]
                    }
                }
            }
            UiToCore::Auth { .. } => unreachable!("auth handled above"),
        };
        Ok(outbound)
    }

    /// Authenticate a client by validating the provided token against the
    /// `UNIFS_DAEMON_TOKEN` environment variable.
    ///
    /// If the environment variable is not set, authentication is disabled
    /// and any token is accepted (dev mode). If set, the token must match
    /// exactly.
    async fn handle_auth(&mut self, token: String) -> Result<Vec<CoreToUi>, IpcdError> {
        let expected = env::var("UNIFS_DAEMON_TOKEN");

        let authenticated = match &expected {
            Ok(expected_token) if expected_token.as_str() == token => {
                tracing::info!(
                    correlation = %self.correlation_id,
                    "client authenticated successfully"
                );
                true
            }
            Ok(_) => {
                tracing::warn!(
                    correlation = %self.correlation_id,
                    "client provided invalid auth token"
                );
                false
            }
            Err(_) => {
                tracing::debug!(
                    correlation = %self.correlation_id,
                    "UNIFS_DAEMON_TOKEN not set, authentication disabled"
                );
                true
            }
        };

        self.authenticated = authenticated;

        if authenticated {
            Ok(vec![CoreToUi::Pong])
        } else {
            Err(IpcdError::Protocol(
                "authentication failed: invalid token".to_owned(),
            ))
        }
    }

    async fn finish_query(
        &self,
        correlation: u64,
        query_handle: QueryHandle,
    ) -> Result<Vec<CoreToUi>, IpcdError> {
        match query_handle.reply_receiver().recv().await {
            Ok(reply) => {
                tracing::debug!(
                    correlation = %self.correlation_id,
                    query_correlation = correlation,
                    reply = ?reply,
                    "query completed"
                );
                Ok(vec![CoreToUi::QueryReply { correlation, reply }])
            }
            Err(_) => {
                tracing::warn!(
                    correlation = %self.correlation_id,
                    query_correlation = correlation,
                    "query stream closed"
                );
                Ok(vec![Self::error(ProtocolError::QueryStreamClosed)])
            }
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
                    tracing::warn!(
                        correlation = %self.correlation_id,
                        request_id = %request_id,
                        "request event stream closed"
                    );
                    outbound.push(Self::error(ProtocolError::RequestStreamClosed));
                    return Ok(outbound);
                }
            };
            let terminal = event.is_terminal();
            outbound.push(CoreToUi::RequestEvent { request_id, event });
            if terminal {
                tracing::debug!(
                    correlation = %self.correlation_id,
                    request_id = %request_id,
                    "command reached terminal event"
                );
                return Ok(outbound);
            }
        }
    }

    fn error(error: ProtocolError) -> CoreToUi {
        CoreToUi::Error {
            message: protocol_error_to_client_message(&error),
        }
    }
}

/// Convert a [`ProtocolError`] to a client-safe error message.
///
/// Protocol error codes are stable identifiers (e.g. "protocol.bus.command.full")
/// that don't leak internal implementation details, secrets, or stack traces.
fn protocol_error_to_client_message(error: &ProtocolError) -> String {
    match error {
        ProtocolError::InvalidErrorCode => "invalid error code".to_owned(),
        ProtocolError::InvalidContextToken => "invalid context token".to_owned(),
        ProtocolError::InvalidProgressRate => "invalid progress rate".to_owned(),
        ProtocolError::CommandBusFull => "command bus full".to_owned(),
        ProtocolError::CommandBusClosed => "command bus closed".to_owned(),
        ProtocolError::QueryBusFull => "query bus full".to_owned(),
        ProtocolError::QueryBusClosed => "query bus closed".to_owned(),
        ProtocolError::QueryReplyClosed => "query reply closed".to_owned(),
        ProtocolError::QueryStreamClosed => "query stream closed".to_owned(),
        ProtocolError::RequestStreamClosed => "request stream closed".to_owned(),
        ProtocolError::EventStreamClosed => "event stream closed".to_owned(),
        ProtocolError::EventStreamOverflowed { skipped } => {
            format!("event stream overflowed, {skipped} events skipped")
        }
    }
}

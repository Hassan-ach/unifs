use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;

use async_channel::{bounded, Receiver};
use futures_util::sink::SinkExt;
use futures_util::stream::{SplitSink, SplitStream, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Mutex;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;
use tracing;

use protocol::{CommandHandle, CoreHandle, CoreToUi, ProtocolError, QueryHandle, UiToCore};
use types::RequestId;
use uuid::Uuid;

use crate::error::IpcdError;
use crate::framing::{deserialize_ui_to_core, serialize};
use protocol::WireEnvelope;

const MAX_MESSAGE_SIZE: usize = 1_048_576;

fn constant_time_eq(a: &str, b: &str) -> bool {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    if a_bytes.len() != b_bytes.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a_bytes.iter().zip(b_bytes.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub struct ClientConnection<S> {
    ws_tx: SplitSink<WebSocketStream<S>, Message>,
    ws_rx: SplitStream<WebSocketStream<S>>,
    handle: CoreHandle,
    event_rx: Receiver<CoreToUi>,
    correlation_id: Uuid,
    authenticated: bool,
    expected_token: Option<String>,
}

impl<S> ClientConnection<S>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    pub fn new(
        ws: WebSocketStream<S>,
        handle: CoreHandle,
        expected_token: Option<String>,
    ) -> (Self, tokio::task::JoinHandle<()>) {
        let correlation_id = Uuid::new_v4();
        let (ws_tx, ws_rx) = ws.split();
        let (event_tx, event_rx) = bounded(256);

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
            expected_token,
        };
        (conn, poller)
    }

    pub async fn run(mut self) -> Result<(), IpcdError> {
        tracing::info!(
            correlation = %self.correlation_id,
            "client connection started"
        );

        loop {
            tokio::select! {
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
                                ))?;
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
                                    ))?;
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
                                    ))?;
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
                            return Err(IpcdError::WebSocket(e));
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
                    return Err(IpcdError::Protocol("authentication required".to_owned()));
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
            UiToCore::Auth { .. } => {
                return Err(IpcdError::Protocol("authentication already handled".to_owned()));
            }
        };
        Ok(outbound)
    }

    async fn handle_auth(&mut self, token: String) -> Result<Vec<CoreToUi>, IpcdError> {
        let authenticated = match &self.expected_token {
            Some(expected_token) if constant_time_eq(expected_token, &token) => {
                tracing::info!(
                    correlation = %self.correlation_id,
                    "client authenticated successfully"
                );
                true
            }
            Some(_) => {
                tracing::warn!(
                    correlation = %self.correlation_id,
                    "client provided invalid auth token"
                );
                false
            }
            None => {
                tracing::debug!(
                    correlation = %self.correlation_id,
                    "no expected token configured, authentication disabled"
                );
                true
            }
        };

        self.authenticated = authenticated;

        if authenticated {
            Ok(vec![CoreToUi::Pong])
        } else {
            Err(IpcdError::Protocol("authentication failed: invalid token".to_owned()))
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
        CoreToUi::Error { message: protocol_error_to_client_message(&error) }
    }
}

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

pub async fn serve_connection<S>(
    ws: WebSocketStream<S>,
    handle: CoreHandle,
    expected_token: Option<String>,
    _peer_addr: SocketAddr,
) -> Result<(), IpcdError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (conn, _poller) = ClientConnection::new(ws, handle, expected_token);
    conn.run().await
}

pub struct ConnectionGuard {
    pub(crate) active_connections: Arc<Mutex<HashSet<uuid::Uuid>>>,
    pub(crate) connection_id: uuid::Uuid,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_time_eq_returns_true_for_equal_strings() {
        assert!(constant_time_eq("hello", "hello"));
        assert!(constant_time_eq("", ""));
        assert!(constant_time_eq("a", "a"));
    }

    #[test]
    fn constant_time_eq_returns_false_for_different_strings() {
        assert!(!constant_time_eq("hello", "world"));
        assert!(!constant_time_eq("abc", "abd"));
    }

    #[test]
    fn constant_time_eq_returns_false_for_different_lengths() {
        assert!(!constant_time_eq("hello", "helloo"));
        assert!(!constant_time_eq("", "a"));
        assert!(!constant_time_eq("a", ""));
    }

    #[test]
    fn protocol_error_client_messages_match_variants() {
        assert_eq!(
            IpcdError::Protocol("command bus full".to_owned()).client_message(),
            "command bus full"
        );
        assert_eq!(
            IpcdError::Protocol("query bus full".to_owned()).client_message(),
            "query bus full"
        );
        assert_eq!(
            IpcdError::Protocol("invalid progress rate".to_owned()).client_message(),
            "invalid progress rate"
        );
        assert_eq!(IpcdError::Tls("boom".to_owned()).client_message(), "TLS error");
        assert_eq!(
            IpcdError::Serialization(
                serde_json::from_str::<serde_json::Value>("{bad").unwrap_err()
            )
            .client_message(),
            "invalid message format"
        );
        assert_eq!(IpcdError::ChannelClosed.client_message(), "service channel closed");
        assert_eq!(IpcdError::InvalidMessage.client_message(), "invalid message format");
    }

    #[tokio::test]
    async fn connection_guard_removes_id_on_drop() {
        let id = uuid::Uuid::new_v4();
        let active = Arc::new(Mutex::new(HashSet::new()));
        active.lock().await.insert(id);

        {
            let _guard =
                ConnectionGuard { active_connections: Arc::clone(&active), connection_id: id };
            assert!(active.lock().await.contains(&id));
        }

        assert!(!active.lock().await.contains(&id));
    }

    #[test]
    fn protocol_error_to_client_message_covers_all_variants() {
        use protocol::ProtocolError;

        assert_eq!(
            protocol_error_to_client_message(&ProtocolError::InvalidErrorCode),
            "invalid error code"
        );
        assert_eq!(
            protocol_error_to_client_message(&ProtocolError::InvalidContextToken),
            "invalid context token"
        );
        assert_eq!(
            protocol_error_to_client_message(&ProtocolError::InvalidProgressRate),
            "invalid progress rate"
        );
        assert_eq!(
            protocol_error_to_client_message(&ProtocolError::CommandBusFull),
            "command bus full"
        );
        assert_eq!(
            protocol_error_to_client_message(&ProtocolError::CommandBusClosed),
            "command bus closed"
        );
        assert_eq!(
            protocol_error_to_client_message(&ProtocolError::QueryBusFull),
            "query bus full"
        );
        assert_eq!(
            protocol_error_to_client_message(&ProtocolError::QueryBusClosed),
            "query bus closed"
        );
        assert_eq!(
            protocol_error_to_client_message(&ProtocolError::QueryReplyClosed),
            "query reply closed"
        );
        assert_eq!(
            protocol_error_to_client_message(&ProtocolError::QueryStreamClosed),
            "query stream closed"
        );
        assert_eq!(
            protocol_error_to_client_message(&ProtocolError::RequestStreamClosed),
            "request stream closed"
        );
        assert_eq!(
            protocol_error_to_client_message(&ProtocolError::EventStreamClosed),
            "event stream closed"
        );
        assert_eq!(
            protocol_error_to_client_message(&ProtocolError::EventStreamOverflowed { skipped: 3 }),
            "event stream overflowed, 3 events skipped"
        );
    }
}

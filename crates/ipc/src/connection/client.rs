use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use async_channel::{bounded, Receiver, Sender};
use futures_util::sink::SinkExt;
use futures_util::stream::{SplitSink, SplitStream, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

use protocol::{CoreHandle, CoreToUi, ProtocolError, UiToCore, WireEnvelope};
use types::RequestId;
use uuid::Uuid;

use crate::error::IpcdError;
use crate::framing::{deserialize_ui_to_core, serialize};

use super::protocol_error_to_client_message;
use super::MAX_MESSAGE_SIZE;

const OUTBOUND_CAPACITY: usize = 256;

pub struct ClientConnection<S> {
    ws_tx: SplitSink<WebSocketStream<S>, Message>,
    ws_rx: SplitStream<WebSocketStream<S>>,
    handle: CoreHandle,
    event_rx: Receiver<CoreToUi>,
    correlation_id: Uuid,
}

impl<S> ClientConnection<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    pub fn new(ws: WebSocketStream<S>, handle: CoreHandle) -> (Self, tokio::task::JoinHandle<()>) {
        let correlation_id = Uuid::new_v4();
        let (ws_tx, ws_rx) = ws.split();
        let (event_tx, event_rx) = bounded(OUTBOUND_CAPACITY);

        let event_handle = handle.clone();
        let event_tx_poller = event_tx.clone();
        let poller_correlation = correlation_id;
        let poller = tokio::spawn(async move {
            let (_, _, mut event_receiver) = event_handle.into_parts();
            while let Some(event) = event_receiver.next().await {
                if event_tx_poller.send(CoreToUi::GlobalEvent(event)).await.is_err() {
                    tracing::debug!(
                        correlation = %poller_correlation,
                        "event channel closed, poller exiting"
                    );
                    return;
                }
            }
            tracing::debug!(
                correlation = %poller_correlation,
                "event stream closed, poller exiting"
            );
        });

        let conn = Self { ws_tx, ws_rx, handle, event_rx, correlation_id };
        (conn, poller)
    }

    pub async fn run(self) -> Result<(), IpcdError> {
        tracing::info!(
            correlation = %self.correlation_id,
            "client connection started"
        );
        let Self { ws_tx, ws_rx, handle, event_rx, correlation_id } = self;
        let (outbound, outgoing) = bounded(OUTBOUND_CAPACITY);
        let writer = tokio::spawn(write_loop(ws_tx, outgoing));
        let result = run_loop(ws_rx, handle, event_rx, outbound.clone(), correlation_id).await;
        outbound.close();
        let _ = writer.await;
        result
    }
}

async fn write_loop<S>(
    mut ws_tx: SplitSink<WebSocketStream<S>, Message>,
    outgoing: Receiver<CoreToUi>,
) where
    S: AsyncRead + AsyncWrite + Unpin,
{
    while let Ok(message) = outgoing.recv().await {
        let json = match serialize(&WireEnvelope::new(message)) {
            Ok(json) => json,
            Err(error) => {
                tracing::error!(error = %error, "outbound message could not be serialized");
                continue;
            }
        };
        if ws_tx.send(Message::Text(json)).await.is_err() {
            return;
        }
    }
    let _ = ws_tx.close().await;
}

async fn run_loop<S>(
    mut ws_rx: SplitStream<WebSocketStream<S>>,
    handle: CoreHandle,
    event_rx: Receiver<CoreToUi>,
    outbound: Sender<CoreToUi>,
    correlation_id: Uuid,
) -> Result<(), IpcdError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let active: Arc<Mutex<HashSet<RequestId>>> = Arc::new(Mutex::new(HashSet::new()));
    loop {
        tokio::select! {
            msg = ws_rx.next() => {
                match msg {
                    Some(Ok(Message::Text(text))) => {
                        if text.len() > MAX_MESSAGE_SIZE {
                            tracing::warn!(
                                correlation = %correlation_id,
                                message_size = text.len(),
                                max_size = MAX_MESSAGE_SIZE,
                                "message exceeds size limit, rejecting"
                            );
                            let error = IpcdError::InvalidMessage;
                            let _ = outbound
                                .send(CoreToUi::Error { message: error.client_message() })
                                .await;
                            return Err(error);
                        }

                        tracing::debug!(
                            correlation = %correlation_id,
                            message_size = text.len(),
                            "received client message"
                        );

                        let envelope = match deserialize_ui_to_core(&text) {
                            Ok(envelope) => envelope,
                            Err(e) => {
                                tracing::warn!(
                                    correlation = %correlation_id,
                                    error = %e,
                                    "failed to deserialize inbound message"
                                );
                                let error = IpcdError::Serialization(e);
                                let _ = outbound
                                    .send(CoreToUi::Error { message: error.client_message() })
                                    .await;
                                return Err(error);
                            }
                        };

                        dispatch(envelope.body, &handle, &outbound, &active, correlation_id).await;
                    }
                    Some(Ok(Message::Close(_))) => {
                        tracing::info!(
                            correlation = %correlation_id,
                            "client sent close frame"
                        );
                        return Ok(());
                    }
                    Some(Err(e)) => {
                        tracing::warn!(
                            correlation = %correlation_id,
                            error = %e,
                            "websocket read error"
                        );
                        return Err(IpcdError::WebSocket(e.to_string()));
                    }
                    None => {
                        tracing::info!(
                            correlation = %correlation_id,
                            "websocket stream ended"
                        );
                        return Ok(());
                    }
                    _ => {}
                }
            }
            event = event_rx.recv() => {
                match event {
                    Ok(event) => {
                        if outbound.send(event).await.is_err() {
                            return Ok(());
                        }
                    }
                    Err(_) => {
                        tracing::debug!(
                            correlation = %correlation_id,
                            "event receiver closed"
                        );
                        return Ok(());
                    }
                }
            }
        }
    }
}

async fn dispatch(
    message: UiToCore,
    handle: &CoreHandle,
    outbound: &Sender<CoreToUi>,
    active: &Arc<Mutex<HashSet<RequestId>>>,
    correlation_id: Uuid,
) {
    match message {
        UiToCore::Auth { .. } => {
            tracing::trace!(correlation = %correlation_id, "legacy auth envelope ignored");
            let _ = outbound.send(CoreToUi::Pong).await;
        }
        UiToCore::Ping => {
            tracing::trace!(correlation = %correlation_id, "handling ping");
            let _ = outbound.send(CoreToUi::Pong).await;
        }
        UiToCore::Query { correlation, query } => {
            tracing::debug!(
                correlation = %correlation_id,
                query_correlation = correlation,
                query = ?query,
                "handling query"
            );
            match handle.query(query) {
                Ok(query_handle) => {
                    let outbound = outbound.clone();
                    tokio::spawn(async move {
                        let response = match query_handle.reply_receiver().recv().await {
                            Ok(reply) => {
                                tracing::debug!(
                                    query_correlation = correlation,
                                    reply = ?reply,
                                    "query completed"
                                );
                                CoreToUi::QueryReply { correlation, reply }
                            }
                            Err(_) => {
                                tracing::warn!(
                                    query_correlation = correlation,
                                    "query stream closed"
                                );
                                CoreToUi::Error {
                                    message: protocol_error_to_client_message(
                                        &ProtocolError::QueryStreamClosed,
                                    ),
                                }
                            }
                        };
                        let _ = outbound.send(response).await;
                    });
                }
                Err(error) => {
                    tracing::warn!(
                        correlation = %correlation_id,
                        query_correlation = correlation,
                        error = %error,
                        "query submission failed"
                    );
                    let _ = outbound
                        .send(CoreToUi::Error { message: protocol_error_to_client_message(&error) })
                        .await;
                }
            }
        }
        UiToCore::Submit { envelope, .. } => {
            let request_id = envelope.request_id();
            tracing::debug!(
                correlation = %correlation_id,
                request_id = %request_id,
                "handling command submission"
            );
            match handle.submit(envelope) {
                Ok(command_handle) => {
                    let inserted = match active.lock() {
                        Ok(mut set) => set.insert(request_id),
                        Err(_) => true,
                    };
                    if !inserted {
                        tracing::debug!(
                            request_id = %request_id,
                            "a forwarder already handles this request"
                        );
                        return;
                    }
                    let outbound = outbound.clone();
                    let active = Arc::clone(active);
                    tokio::spawn(async move {
                        forward_request_events(request_id, command_handle, outbound).await;
                        if let Ok(mut set) = active.lock() {
                            set.remove(&request_id);
                        }
                    });
                }
                Err(error) => {
                    tracing::warn!(
                        correlation = %correlation_id,
                        request_id = %request_id,
                        error = %error,
                        "command submission failed"
                    );
                    let _ = outbound
                        .send(CoreToUi::Error { message: protocol_error_to_client_message(&error) })
                        .await;
                }
            }
        }
    }
}

async fn forward_request_events(
    request_id: RequestId,
    command_handle: protocol::CommandHandle,
    outbound: Sender<CoreToUi>,
) {
    let receiver = command_handle.event_receiver();
    loop {
        match receiver.recv().await {
            Ok(event) => {
                let terminal = event.is_terminal();
                if outbound.send(CoreToUi::RequestEvent { request_id, event }).await.is_err() {
                    return;
                }
                if terminal {
                    tracing::debug!(
                        request_id = %request_id,
                        "command reached terminal event"
                    );
                    return;
                }
            }
            Err(_) => {
                tracing::warn!(
                    request_id = %request_id,
                    "request event stream closed"
                );
                let _ = outbound
                    .send(CoreToUi::Error {
                        message: protocol_error_to_client_message(
                            &ProtocolError::RequestStreamClosed,
                        ),
                    })
                    .await;
                return;
            }
        }
    }
}

pub async fn serve_connection<S>(
    ws: WebSocketStream<S>,
    handle: CoreHandle,
) -> Result<(), IpcdError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (conn, poller) = ClientConnection::new(ws, handle);
    let result = conn.run().await;
    poller.abort();
    result
}

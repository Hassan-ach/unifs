use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use async_channel::{bounded, Receiver, Sender};
use futures_util::sink::SinkExt;
use futures_util::stream::{SplitSink, SplitStream, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

use protocol::{
    CoreHandle, CoreToUi, ProtocolError, Query, QueryReply, QueryResult, UiToCore, WireEnvelope,
};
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
        UiToCore::Ping => {
            tracing::trace!(correlation = %correlation_id, "handling ping");
            let _ = outbound.send(CoreToUi::Pong).await;
        }
        UiToCore::Query { correlation, query } => {
            tracing::debug!(
                correlation = %correlation_id,
                query_correlation = correlation,
                query = %query_summary(&query),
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
                                    reply = %reply_summary(&reply),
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

fn query_summary(query: &Query) -> String {
    match query {
        Query::ListFolder { .. } => "list_folder".to_owned(),
        Query::GetFile { .. } => "get_file".to_owned(),
        Query::ResolvePath { .. } => "resolve_path".to_owned(),
        Query::Search { limit, .. } => format!("search limit={limit:?}"),
        Query::ListAccounts => "list_accounts".to_owned(),
        Query::GetStorageStats => "get_storage_stats".to_owned(),
        Query::GetRecoveryStatus => "get_recovery_status".to_owned(),
        Query::GetSettings => "get_settings".to_owned(),
        Query::GetOperations => "get_operations".to_owned(),
        Query::GetSessionState => "get_session_state".to_owned(),
        Query::GetThumbnail { .. } => "get_thumbnail".to_owned(),
        Query::ListOperationsDetailed => "list_operations_detailed".to_owned(),
        Query::ListJournal { limit, kind, state } => {
            format!(
                "list_journal limit={limit:?} kind={} state={}",
                kind.is_some(),
                state.is_some()
            )
        }
        Query::GetLogs { limit, level, contains } => {
            format!(
                "get_logs limit={limit:?} level={} contains={}",
                level.is_some(),
                contains.is_some()
            )
        }
    }
}

fn reply_summary(reply: &QueryReply) -> String {
    match reply {
        QueryReply::Ok(result) => match result {
            QueryResult::FolderListing(listing) => {
                format!("folder_listing entries={}", listing.entries.len())
            }
            QueryResult::File(_) => "file".to_owned(),
            QueryResult::ResolvedPath(_) => "resolved_path".to_owned(),
            QueryResult::SearchResults(results) => {
                format!("search matches={}", results.matches.len())
            }
            QueryResult::Accounts(accounts) => format!("accounts={}", accounts.accounts.len()),
            QueryResult::StorageStats(_) => "storage_stats".to_owned(),
            QueryResult::RecoveryStatus(_) => "recovery_status".to_owned(),
            QueryResult::Settings(_) => "settings".to_owned(),
            QueryResult::Operations(operations) => {
                format!("operations={}", operations.operations.len())
            }
            QueryResult::OperationsDetailed(operations) => {
                format!("operations_detailed operations={}", operations.operations.len())
            }
            QueryResult::SessionState(_) => "session_state".to_owned(),
            QueryResult::Thumbnail(thumbnail) => {
                format!("thumbnail image={}", thumbnail.image.is_some())
            }
            QueryResult::Journal(journal) => format!("journal entries={}", journal.entries.len()),
            QueryResult::Logs(logs) => format!("logs lines={}", logs.lines.len()),
        },
        QueryReply::Failed(error) => format!("failed code={} kind={:?}", error.code, error.kind),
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use protocol::{
        ContextToken, ErrorCode, ErrorContext, ErrorDto, FolderListing, LogLevel, LogLine, LogList,
        NodeSummary, Query, QueryReply, QueryResult, SearchResults,
    };
    use types::{ErrorKind, NodeId, NodeKind, NodeStatus};
    use uuid::Uuid;

    use super::{query_summary, reply_summary};

    fn node_id() -> NodeId {
        NodeId::from_uuid(Uuid::new_v4())
    }

    fn node_summary(name: &str) -> NodeSummary {
        NodeSummary {
            node_id: node_id(),
            parent_id: None,
            kind: NodeKind::File,
            name: name.to_owned(),
            size_bytes: None,
            stored_size_bytes: None,
            encryption_mode: None,
            status: NodeStatus::Complete,
            part_count: 0,
            has_thumbnail: false,
        }
    }

    fn log_line(message: &str) -> LogLine {
        LogLine {
            timestamp: "2026-12-20T20:05:07Z".to_owned(),
            level: LogLevel::Info,
            target: "unifsd".to_owned(),
            message: message.to_owned(),
            fields: BTreeMap::from([("secret_field".to_owned(), "secret_value".to_owned())]),
        }
    }

    fn assert_single_line(summary: &str) {
        assert!(!summary.contains('\n'), "summary spans multiple lines: {summary}");
    }

    #[test]
    fn get_logs_query_summary_keeps_indicators_but_not_contains_text() {
        let query = Query::GetLogs {
            limit: Some(25),
            level: Some(LogLevel::Warn),
            contains: Some("needle-secret".to_owned()),
        };

        let summary = query_summary(&query);

        assert!(summary.contains("limit=Some(25)"));
        assert!(summary.contains("level=true"));
        assert!(summary.contains("contains=true"));
        assert!(!summary.contains("needle-secret"));
        assert_single_line(&summary);
    }

    #[test]
    fn logs_reply_summary_counts_lines_without_exposing_contents() {
        let reply = QueryReply::Ok(QueryResult::Logs(LogList {
            lines: vec![log_line("super-secret-log-message"), log_line("another line")],
        }));

        let summary = reply_summary(&reply);

        assert_eq!(summary, "logs lines=2");
        assert!(!summary.contains("super-secret-log-message"));
        assert!(!summary.contains("secret_field"));
        assert!(!summary.contains("secret_value"));
        assert_single_line(&summary);
    }

    #[test]
    fn failed_reply_summary_keeps_code_and_kind_but_not_context() {
        let error = ErrorDto::new(
            ErrorCode::new("storage.delete.failed").unwrap(),
            ErrorKind::Transient,
            ErrorContext::new()
                .with_node_id(node_id())
                .with_field(ContextToken::new("secret_context_field").unwrap()),
        );

        let summary = reply_summary(&QueryReply::Failed(error));

        assert!(summary.contains("storage.delete.failed"));
        assert!(summary.contains("Transient"));
        assert!(!summary.contains("secret_context_field"));
        assert_single_line(&summary);
    }

    #[test]
    fn listing_reply_summaries_count_entries() {
        let folder = QueryReply::Ok(QueryResult::FolderListing(FolderListing {
            parent_id: node_id(),
            entries: vec![node_summary("a.md"), node_summary("b.md")],
        }));
        let search = QueryReply::Ok(QueryResult::SearchResults(SearchResults {
            text: "needle-secret".to_owned(),
            matches: vec![node_summary("a.md")],
        }));

        assert_eq!(reply_summary(&folder), "folder_listing entries=2");
        assert_eq!(reply_summary(&search), "search matches=1");
        assert!(!reply_summary(&search).contains("needle-secret"));
    }

    #[test]
    fn log_line_with_newline_still_summarizes_to_one_line() {
        let reply =
            QueryReply::Ok(QueryResult::Logs(LogList { lines: vec![log_line("line\nbreak")] }));

        assert_single_line(&reply_summary(&reply));
    }
}

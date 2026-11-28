use std::sync::Arc;

use async_channel::Receiver;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::sync::Mutex;
use unifs_protocol::{
    Command, CommandRequest, CommandResult, GlobalEvent, OperationKind, QueryEnvelope, QueryReply,
    RequestEvent, RequestEventSender, SyncState, SyncStateChanged,
};
use unifs_types::RequestId;

use crate::commands;
use crate::error::AppError;
use crate::ops::{self, OperationRegistry, Registration};
use crate::queries;
use crate::state::CoreState;

pub(crate) async fn serve(
    commands: Receiver<CommandRequest>,
    queries: Receiver<QueryEnvelope>,
    state: Arc<Mutex<CoreState>>,
    operations: Arc<OperationRegistry>,
    runtime: Handle,
    mut shutdown: watch::Receiver<bool>,
) {
    loop {
        tokio::select! {
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    break;
                }
            }
            request = commands.recv() => {
                match request {
                    Ok(request) => {
                        let state = Arc::clone(&state);
                        let operations = Arc::clone(&operations);
                        let runtime = runtime.clone();
                        drop(tokio::task::spawn_blocking(move || {
                            runtime.block_on(handle_command(request, state, operations));
                        }));
                    }
                    Err(_) => break,
                }
            }
            envelope = queries.recv() => {
                match envelope {
                    Ok(envelope) => {
                        let state = Arc::clone(&state);
                        let runtime = runtime.clone();
                        drop(tokio::task::spawn_blocking(move || {
                            runtime.block_on(handle_query(envelope, state));
                        }));
                    }
                    Err(_) => break,
                }
            }
        }
    }
}

async fn handle_command(
    request: CommandRequest,
    state: Arc<Mutex<CoreState>>,
    operations: Arc<OperationRegistry>,
) {
    let (envelope, events) = request.into_parts();
    let (request_id, command) = envelope.into_parts();
    let kind = command.kind();
    let span = tracing::info_span!("command", request_id = %request_id, kind = ?kind);
    let _guard = span.enter();
    tracing::info!(command = ?kind, "command.started");
    match operations.register(request_id, kind) {
        Registration::New(new_operation) => {
            let _ = events.send(RequestEvent::Accepted);
            let mutates = ops::is_mutation(OperationKind::from(kind));
            if new_operation.cancel.is_cancelled() {
                let terminal = RequestEvent::Failed(
                    AppError::OperationCancelled.to_dto(Some(request_id), None),
                );
                let _ = events.send(operations.finish(request_id, terminal));
                if mutates {
                    emit_sync_change(&state, &operations).await;
                }
                return;
            }
            operations.mark_running(request_id);
            if mutates {
                emit_sync_change(&state, &operations).await;
            }
            let terminal = if let Command::CancelOperation { target_request_id } = &command {
                match operations.cancel(*target_request_id) {
                    Ok(()) => RequestEvent::Completed(CommandResult::OperationCancelled {
                        target_request_id: *target_request_id,
                    }),
                    Err(error) => RequestEvent::Failed(error.to_dto(Some(request_id), None)),
                }
            } else {
                execute(&state, request_id, &command, &events, &new_operation.cancel).await
            };
            let terminal = operations.finish(request_id, terminal);
            if mutates {
                emit_sync_change(&state, &operations).await;
            }
            let _ = events.send(terminal);
            tracing::info!(command = ?kind, "command.finished");
        }
        Registration::Replay { terminal, receiver } => {
            let _ = events.send(RequestEvent::Accepted);
            let event = match terminal {
                Some(event) => Some(event),
                None => ops::wait_terminal(receiver).await,
            };
            let event = event.unwrap_or_else(|| {
                RequestEvent::Failed(
                    AppError::Protocol(unifs_protocol::ProtocolError::RequestStreamClosed)
                        .to_dto(Some(request_id), None),
                )
            });
            let _ = events.send(event);
        }
    }
}

async fn emit_sync_change(state: &Arc<Mutex<CoreState>>, operations: &OperationRegistry) {
    let guard = state.lock().await;
    let sync = if guard.sync_paused { SyncState::PausedForRotation } else { SyncState::Idle };
    let revision = guard.applied.applied_through();
    let _ = guard.global.try_broadcast(GlobalEvent::SyncStateChanged(SyncStateChanged {
        state: sync,
        last_synced_revision: Some(revision),
        pending_local_changes: operations.running_mutations(),
    }));
}

async fn execute(
    state: &Arc<Mutex<CoreState>>,
    request_id: RequestId,
    command: &unifs_protocol::Command,
    events: &RequestEventSender,
    cancel: &unifs_provider_api::CancelFlag,
) -> RequestEvent {
    let mut guard = state.lock().await;
    let vault_id = guard.context_vault_id();
    let result = commands::execute(&mut guard, request_id, command, events, cancel).await;
    drop(guard);
    match result {
        Ok(result) => RequestEvent::Completed(result),
        Err(error) => RequestEvent::Failed(error.to_dto(Some(request_id), vault_id)),
    }
}

async fn handle_query(envelope: QueryEnvelope, state: Arc<Mutex<CoreState>>) {
    let (query, reply) = envelope.into_parts();
    let guard = state.lock().await;
    let vault_id = guard.context_vault_id();
    let result = queries::execute(&guard, &query);
    drop(guard);
    let response = match result {
        Ok(result) => QueryReply::Ok(result),
        Err(error) => QueryReply::Failed(error.to_dto(None, vault_id)),
    };
    let _ = send_query_reply(reply, response);
}

fn send_query_reply(
    reply: unifs_protocol::QueryReplySender,
    response: QueryReply,
) -> Result<(), unifs_protocol::ProtocolError> {
    match response {
        QueryReply::Ok(result) => reply.reply(result),
        QueryReply::Failed(error) => reply.fail(error),
    }
}

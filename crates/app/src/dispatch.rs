use std::sync::Arc;

use async_channel::Receiver;
use protocol::{
    Command, CommandRequest, CommandResult, GlobalEvent, OperationKind, Query, QueryEnvelope,
    QueryReply, RequestEvent, RequestEventSender, SessionState, SyncState, SyncStateChanged,
};
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::sync::Mutex;
use types::RequestId;

use crate::commands;
use crate::error::AppError;
use crate::ops::{self, NewOperation, OperationRegistry, Registration};
use crate::queries::{self, QuerySource};
use crate::state::CoreState;

enum Prepared {
    New(NewOperation),
    Replay { terminal: Option<RequestEvent>, receiver: watch::Receiver<Option<RequestEvent>> },
}

fn prepare(request: &CommandRequest, operations: &OperationRegistry) -> Prepared {
    let (request_id, kind) =
        { (request.envelope().request_id(), request.envelope().command().kind()) };
    match operations.register(request_id, kind) {
        Ok(Registration::New(operation)) => Prepared::New(operation),
        Ok(Registration::Replay { terminal, receiver }) => Prepared::Replay { terminal, receiver },
        Err(error) => Prepared::Replay {
            terminal: Some(RequestEvent::Failed(error.to_dto(Some(request_id), None))),
            receiver: watch::channel(None).1,
        },
    }
}

fn worker_capacity<T>(ingress: &Receiver<T>) -> usize {
    ingress.capacity().unwrap_or(1).max(1)
}

pub(crate) async fn serve(
    commands: Receiver<CommandRequest>,
    queries: Receiver<QueryEnvelope>,
    state: Arc<Mutex<CoreState>>,
    operations: Arc<OperationRegistry>,
    query_context: Option<Arc<queries::QueryContext>>,
    runtime: Handle,
    mut shutdown: watch::Receiver<bool>,
) {
    let (worker_sender, worker_receiver) =
        async_channel::bounded::<(CommandRequest, NewOperation)>(worker_capacity(&commands));
    let command_state = Arc::clone(&state);
    let command_operations = Arc::clone(&operations);
    let command_context = query_context.clone();
    let mut command_shutdown = shutdown.clone();
    let command_runtime = runtime.clone();
    std::thread::spawn(move || {
        command_runtime.block_on(async move {
            loop {
                tokio::select! {
                    changed = command_shutdown.changed() => {
                        if changed.is_err() || *command_shutdown.borrow() {
                            break;
                        }
                    }
                    request = worker_receiver.recv() => {
                        match request {
                            Ok((request, operation)) => {
                                run_command(
                                    request,
                                    operation,
                                    Arc::clone(&command_state),
                                    Arc::clone(&command_operations),
                                    command_context.clone(),
                                )
                                .await;
                            }
                            Err(_) => break,
                        }
                    }
                }
            }
        });
    });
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
                        let prepared = prepare(&request, &operations);
                        match prepared {
                            Prepared::New(operation) => {
                                if matches!(
                                    request.envelope().command(),
                                    Command::CancelOperation { .. }
                                ) {
                                    run_cancel(request, operation, &operations);
                                } else if worker_sender.send((request, operation)).await.is_err() {
                                    break;
                                }
                            }
                            Prepared::Replay { terminal, receiver } => {
                                tokio::spawn(replay_command(request, terminal, receiver));
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            envelope = queries.recv() => {
                match envelope {
                    Ok(envelope) => {
                        let state = Arc::clone(&state);
                        let query_context = query_context.clone();
                        let runtime = runtime.clone();
                        drop(tokio::task::spawn_blocking(move || {
                            runtime.block_on(handle_query(envelope, state, query_context));
                        }));
                    }
                    Err(_) => break,
                }
            }
        }
    }
}

fn run_cancel(
    request: CommandRequest,
    new_operation: NewOperation,
    operations: &OperationRegistry,
) {
    let (envelope, events) = request.into_parts();
    let (request_id, command) = envelope.into_parts();
    let _ = events.send(RequestEvent::Accepted);
    let terminal = if new_operation.cancel.is_cancelled() {
        RequestEvent::Failed(AppError::OperationCancelled.to_dto(Some(request_id), None))
    } else {
        match &command {
            Command::CancelOperation { target_request_id } => {
                match operations.cancel(*target_request_id) {
                    Ok(()) => RequestEvent::Completed(CommandResult::OperationCancelled {
                        target_request_id: *target_request_id,
                    }),
                    Err(error) => RequestEvent::Failed(error.to_dto(Some(request_id), None)),
                }
            }
            _ => RequestEvent::Failed(AppError::InvalidErrorCode.to_dto(Some(request_id), None)),
        }
    };
    let terminal = operations.finish(request_id, terminal);
    let _ = events.send(terminal);
}

async fn replay_command(
    request: CommandRequest,
    terminal: Option<RequestEvent>,
    receiver: watch::Receiver<Option<RequestEvent>>,
) {
    let (_, events) = request.into_parts();
    let _ = events.send(RequestEvent::Accepted);
    let event = match terminal {
        Some(event) => Some(event),
        None => ops::wait_terminal(receiver).await,
    };
    let event = event.unwrap_or_else(|| {
        RequestEvent::Failed(
            AppError::Protocol(protocol::ProtocolError::RequestStreamClosed).to_dto(None, None),
        )
    });
    let _ = events.send(event);
}

async fn run_command(
    request: CommandRequest,
    new_operation: NewOperation,
    state: Arc<Mutex<CoreState>>,
    operations: Arc<OperationRegistry>,
    query_context: Option<Arc<queries::QueryContext>>,
) {
    let (envelope, events) = request.into_parts();
    let (request_id, command) = envelope.into_parts();
    let kind = command.kind();
    let span = tracing::info_span!("command", request_id = %request_id, kind = ?kind);
    let _guard = span.enter();
    tracing::info!(command = ?kind, "command.started");
    let _ = events.send(RequestEvent::Accepted);
    let mutates = ops::is_mutation(OperationKind::from(kind));
    if new_operation.cancel.is_cancelled() {
        let terminal =
            RequestEvent::Failed(AppError::OperationCancelled.to_dto(Some(request_id), None));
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
    crate::maintenance::run(&state).await;
    if let Some(context) = &query_context {
        let guard = state.lock().await;
        context.sync(&guard);
    }
    let _ = events.send(terminal.clone());
    match &terminal {
        RequestEvent::Failed(dto) => {
            tracing::warn!(command = ?kind, code = %dto.code, failure_kind = ?dto.kind, "command.failed");
        }
        _ => tracing::info!(command = ?kind, "command.finished"),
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
    command: &protocol::Command,
    events: &RequestEventSender,
    cancel: &provider_api::CancelFlag,
) -> RequestEvent {
    let vault_id = { state.lock().await.context_vault_id() };
    let result = commands::execute(state, request_id, command, events, cancel).await;
    match result {
        Ok(result) => RequestEvent::Completed(result),
        Err(error) => RequestEvent::Failed(error.to_dto(Some(request_id), vault_id)),
    }
}

async fn handle_query(
    envelope: QueryEnvelope,
    state: Arc<Mutex<CoreState>>,
    query_context: Option<Arc<queries::QueryContext>>,
) {
    let (query, reply) = envelope.into_parts();
    if matches!(&query, Query::GetSessionState) {
        let stale = match &query_context {
            Some(context) => match context.session_state() {
                Ok(state) => state == SessionState::NoVault,
                Err(_) => true,
            },
            None => true,
        };
        if stale {
            let mut guard = state.lock().await;
            guard.probe_remote_vault().await;
            if let Some(context) = &query_context {
                context.sync(&guard);
            }
        }
    }
    let (result, vault_id) = match &query_context {
        Some(context) => (queries::execute(context.as_ref(), &query), context.vault_id()),
        None => {
            let guard = state.lock().await;
            (queries::execute(&*guard, &query), guard.context_vault_id())
        }
    };
    let response = match result {
        Ok(result) => QueryReply::Ok(result),
        Err(error) => QueryReply::Failed(error.to_dto(None, vault_id)),
    };
    let _ = send_query_reply(reply, response);
}

fn send_query_reply(
    reply: protocol::QueryReplySender,
    response: QueryReply,
) -> Result<(), protocol::ProtocolError> {
    match response {
        QueryReply::Ok(result) => reply.reply(result),
        QueryReply::Failed(error) => reply.fail(error),
    }
}

#[cfg(test)]
mod tests;

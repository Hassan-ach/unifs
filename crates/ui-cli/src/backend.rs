use std::path::PathBuf;
use std::time::Duration;

use app::AppError;
use protocol::{
    Command, CommandEnvelope, CommandHandle, CoreHandle, ProtocolError, Query, QueryHandle,
    QueryReply, QueryResult, RequestEvent, SecretString,
};
use types::{AccountId, EncryptionMode, NodeId, ProviderId, RequestId};
use uuid::Uuid;

fn map_err(error: ProtocolError) -> AppError {
    AppError::from(error)
}

/// Submit a command and return its handle for polling.
///
/// All backend operations go through these functions so that CLI subcommands
/// and the TUI share the same code path.
pub fn submit_connect_account(
    core: &CoreHandle,
    provider: ProviderId,
) -> Result<CommandHandle, AppError> {
    let command = Command::ConnectAccount { provider, reconnect_account_id: None };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope).map_err(map_err)
}

pub fn submit_disconnect_account(
    core: &CoreHandle,
    account_id: AccountId,
) -> Result<CommandHandle, AppError> {
    let command = Command::DisconnectAccount { account_id };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope).map_err(map_err)
}

pub fn submit_remove_account(
    core: &CoreHandle,
    account_id: AccountId,
) -> Result<CommandHandle, AppError> {
    let command = Command::RemoveAccount { account_id };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope).map_err(map_err)
}

pub fn submit_create_vault(
    core: &CoreHandle,
    password: String,
    encryption_default: EncryptionMode,
) -> Result<CommandHandle, AppError> {
    let command =
        Command::CreateVault { password: SecretString::new(password), encryption_default };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope).map_err(map_err)
}

pub fn submit_unlock_vault(core: &CoreHandle, password: String) -> Result<CommandHandle, AppError> {
    let command = Command::UnlockVault { password: SecretString::new(password) };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope).map_err(map_err)
}

pub fn submit_change_password(
    core: &CoreHandle,
    current_password: String,
    new_password: String,
) -> Result<CommandHandle, AppError> {
    let command = Command::ChangePassword {
        current_password: SecretString::new(current_password),
        new_password: SecretString::new(new_password),
    };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope).map_err(map_err)
}

pub fn submit_set_encryption_default(
    core: &CoreHandle,
    mode: EncryptionMode,
) -> Result<CommandHandle, AppError> {
    let command = Command::SetEncryptionDefault { mode };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope).map_err(map_err)
}

pub fn submit_upload_files(
    core: &CoreHandle,
    parent_id: NodeId,
    paths: Vec<PathBuf>,
) -> Result<CommandHandle, AppError> {
    let command = Command::UploadFiles { parent_id, paths, encryption: None };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope).map_err(map_err)
}

pub fn submit_download_file(
    core: &CoreHandle,
    file_id: NodeId,
    destination: PathBuf,
) -> Result<CommandHandle, AppError> {
    let command = Command::DownloadFile { file_id, destination };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope).map_err(map_err)
}

pub fn submit_create_folder(
    core: &CoreHandle,
    parent_id: NodeId,
    name: String,
) -> Result<CommandHandle, AppError> {
    let command = Command::CreateFolder { parent_id, name };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope).map_err(map_err)
}

pub fn submit_rename(
    core: &CoreHandle,
    node_id: NodeId,
    new_name: String,
) -> Result<CommandHandle, AppError> {
    let command = Command::Rename { node_id, new_name };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope).map_err(map_err)
}

pub fn submit_move(
    core: &CoreHandle,
    node_id: NodeId,
    new_parent_id: NodeId,
) -> Result<CommandHandle, AppError> {
    let command = Command::Move { node_id, new_parent_id };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope).map_err(map_err)
}

pub fn submit_delete(core: &CoreHandle, node_id: NodeId) -> Result<CommandHandle, AppError> {
    let command = Command::Delete { node_id };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope).map_err(map_err)
}

pub fn submit_cancel_operation(
    core: &CoreHandle,
    target_request_id: RequestId,
) -> Result<CommandHandle, AppError> {
    let command = Command::CancelOperation { target_request_id };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope).map_err(map_err)
}

/// Submit a query and return its handle for polling.
pub fn query_session_state(core: &CoreHandle) -> Result<QueryHandle, AppError> {
    core.query(Query::GetSessionState).map_err(map_err)
}

pub fn query_accounts(core: &CoreHandle) -> Result<QueryHandle, AppError> {
    core.query(Query::ListAccounts).map_err(map_err)
}

pub fn query_folder(core: &CoreHandle, parent_id: NodeId) -> Result<QueryHandle, AppError> {
    core.query(Query::ListFolder { parent_id }).map_err(map_err)
}

pub fn query_resolve_path(
    core: &CoreHandle,
    path: Vec<String>,
) -> Result<QueryHandle, AppError> {
    core.query(Query::ResolvePath { path }).map_err(map_err)
}

pub fn query_settings(core: &CoreHandle) -> Result<QueryHandle, AppError> {
    core.query(Query::GetSettings).map_err(map_err)
}

pub fn query_search(
    core: &CoreHandle,
    text: String,
    limit: Option<u32>,
) -> Result<QueryHandle, AppError> {
    core.query(Query::Search { text, limit }).map_err(map_err)
}

pub fn query_storage_stats(core: &CoreHandle) -> Result<QueryHandle, AppError> {
    core.query(Query::GetStorageStats).map_err(map_err)
}

pub fn query_operations(core: &CoreHandle) -> Result<QueryHandle, AppError> {
    core.query(Query::GetOperations).map_err(map_err)
}

pub fn query_file(core: &CoreHandle, file_id: NodeId) -> Result<QueryHandle, AppError> {
    core.query(Query::GetFile { file_id }).map_err(map_err)
}

pub fn query_recovery_status(core: &CoreHandle) -> Result<QueryHandle, AppError> {
    core.query(Query::GetRecoveryStatus).map_err(map_err)
}

/// Block until a command reaches a terminal state (Completed or Failed).
///
/// Intended for CLI subcommand use; the TUI polls handles asynchronously
/// instead of blocking.
pub fn wait_for_command_terminal(
    handle: &CommandHandle,
    timeout: Duration,
) -> Option<RequestEvent> {
    let start = std::time::Instant::now();
    while start.elapsed() < timeout {
        match handle.try_next_event() {
            Ok(Some(event)) => {
                if event.is_terminal() {
                    return Some(event);
                }
            }
            Ok(None) => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return None,
        }
    }
    None
}

/// Block until a query reply arrives.
///
/// Intended for CLI subcommand use; the TUI polls handles asynchronously
/// instead of blocking.
pub fn wait_for_query_result(handle: &QueryHandle, timeout: Duration) -> Option<QueryResult> {
    let start = std::time::Instant::now();
    while start.elapsed() < timeout {
        match handle.try_receive() {
            Ok(Some(QueryReply::Ok(result))) => return Some(result),
            Ok(Some(QueryReply::Failed(_))) => return None,
            Ok(None) => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return None,
        }
    }
    None
}

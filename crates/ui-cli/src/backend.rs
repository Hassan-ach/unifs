use std::path::PathBuf;
use std::time::Duration;

use protocol::{
    Command, CommandEnvelope, CommandHandle, CoreHandle, ErrorDto, JournalKind, JournalState,
    LogLevel, ProtocolError, Query, QueryHandle, QueryReply, QueryResult, RequestEvent,
    SecretString,
};

pub const DEFAULT_COMMAND_TIMEOUT: Duration = Duration::from_secs(60);
pub const CONNECT_ACCOUNT_TIMEOUT: Duration = Duration::from_secs(320);
pub const CREATE_VAULT_TIMEOUT: Duration = Duration::from_secs(300);
use types::{AccountId, EncryptionMode, NodeId, ProviderId, RequestId};
use uuid::Uuid;

pub fn submit_connect_account(
    core: &CoreHandle,
    provider: ProviderId,
) -> Result<CommandHandle, ProtocolError> {
    let command = Command::ConnectAccount { provider, reconnect_account_id: None };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_disconnect_account(
    core: &CoreHandle,
    account_id: AccountId,
) -> Result<CommandHandle, ProtocolError> {
    let command = Command::DisconnectAccount { account_id };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_remove_account(
    core: &CoreHandle,
    account_id: AccountId,
) -> Result<CommandHandle, ProtocolError> {
    let command = Command::RemoveAccount { account_id };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_create_vault(
    core: &CoreHandle,
    password: String,
    encryption_default: EncryptionMode,
) -> Result<CommandHandle, ProtocolError> {
    let command =
        Command::CreateVault { password: SecretString::new(password), encryption_default };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_unlock_vault(
    core: &CoreHandle,
    password: String,
) -> Result<CommandHandle, ProtocolError> {
    let command = Command::UnlockVault { password: SecretString::new(password) };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_change_password(
    core: &CoreHandle,
    current_password: String,
    new_password: String,
) -> Result<CommandHandle, ProtocolError> {
    let command = Command::ChangePassword {
        current_password: SecretString::new(current_password),
        new_password: SecretString::new(new_password),
    };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_set_encryption_default(
    core: &CoreHandle,
    mode: EncryptionMode,
) -> Result<CommandHandle, ProtocolError> {
    let command = Command::SetEncryptionDefault { mode };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_upload_files(
    core: &CoreHandle,
    parent_id: NodeId,
    paths: Vec<PathBuf>,
) -> Result<CommandHandle, ProtocolError> {
    let command = Command::UploadFiles { parent_id, paths, encryption: None };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_download_file(
    core: &CoreHandle,
    file_id: NodeId,
    destination: PathBuf,
) -> Result<CommandHandle, ProtocolError> {
    let command = Command::DownloadFile { file_id, destination };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_create_folder(
    core: &CoreHandle,
    parent_id: NodeId,
    name: String,
) -> Result<CommandHandle, ProtocolError> {
    let command = Command::CreateFolder { parent_id, name };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_rename(
    core: &CoreHandle,
    node_id: NodeId,
    new_name: String,
) -> Result<CommandHandle, ProtocolError> {
    let command = Command::Rename { node_id, new_name };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_move(
    core: &CoreHandle,
    node_id: NodeId,
    new_parent_id: NodeId,
) -> Result<CommandHandle, ProtocolError> {
    let command = Command::Move { node_id, new_parent_id };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_delete(core: &CoreHandle, node_id: NodeId) -> Result<CommandHandle, ProtocolError> {
    let command = Command::Delete { node_id };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_cancel_operation(
    core: &CoreHandle,
    target_request_id: RequestId,
) -> Result<CommandHandle, ProtocolError> {
    let command = Command::CancelOperation { target_request_id };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_unlock_with_recovery_key(
    core: &CoreHandle,
    recovery_key: String,
    new_password: String,
) -> Result<CommandHandle, ProtocolError> {
    let command = Command::UnlockWithRecoveryKey {
        recovery_key: SecretString::new(recovery_key),
        new_password: SecretString::new(new_password),
    };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_regenerate_recovery_keys(
    core: &CoreHandle,
    password: String,
) -> Result<CommandHandle, ProtocolError> {
    let command = Command::RegenerateRecoveryKeys { password: SecretString::new(password) };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_confirm_recovery_keys(core: &CoreHandle) -> Result<CommandHandle, ProtocolError> {
    let command = Command::ConfirmRecoveryKeysSaved;
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_acknowledge_recovery_keys(core: &CoreHandle) -> Result<CommandHandle, ProtocolError> {
    let command = Command::AcknowledgeRecoveryKeys;
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn submit_rotate_vault_key(
    core: &CoreHandle,
    password: String,
) -> Result<CommandHandle, ProtocolError> {
    let command = Command::RotateVaultKey { password: SecretString::new(password) };
    let envelope = CommandEnvelope::new(RequestId::from_uuid(Uuid::new_v4()), command);
    core.submit(envelope)
}

pub fn query_session_state(core: &CoreHandle) -> Result<QueryHandle, ProtocolError> {
    core.query(Query::GetSessionState)
}

pub fn query_accounts(core: &CoreHandle) -> Result<QueryHandle, ProtocolError> {
    core.query(Query::ListAccounts)
}

pub fn query_folder(core: &CoreHandle, parent_id: NodeId) -> Result<QueryHandle, ProtocolError> {
    core.query(Query::ListFolder { parent_id })
}

pub fn query_resolve_path(
    core: &CoreHandle,
    path: Vec<String>,
) -> Result<QueryHandle, ProtocolError> {
    core.query(Query::ResolvePath { path })
}

pub fn query_settings(core: &CoreHandle) -> Result<QueryHandle, ProtocolError> {
    core.query(Query::GetSettings)
}

pub fn query_search(
    core: &CoreHandle,
    text: String,
    limit: Option<u32>,
) -> Result<QueryHandle, ProtocolError> {
    core.query(Query::Search { text, limit })
}

pub fn query_storage_stats(core: &CoreHandle) -> Result<QueryHandle, ProtocolError> {
    core.query(Query::GetStorageStats)
}

pub fn query_operations(core: &CoreHandle) -> Result<QueryHandle, ProtocolError> {
    core.query(Query::GetOperations)
}

pub fn query_journal(
    core: &CoreHandle,
    limit: u32,
    kind: Option<JournalKind>,
    state: Option<JournalState>,
) -> Result<QueryHandle, ProtocolError> {
    core.query(Query::ListJournal { limit: Some(limit), kind, state })
}

pub fn query_logs(
    core: &CoreHandle,
    limit: u32,
    level: Option<LogLevel>,
    contains: Option<String>,
) -> Result<QueryHandle, ProtocolError> {
    core.query(Query::GetLogs { limit: Some(limit), level, contains })
}

pub fn query_file(core: &CoreHandle, file_id: NodeId) -> Result<QueryHandle, ProtocolError> {
    core.query(Query::GetFile { file_id })
}

pub fn query_recovery_status(core: &CoreHandle) -> Result<QueryHandle, ProtocolError> {
    core.query(Query::GetRecoveryStatus)
}

pub fn format_command_error(error: &ErrorDto) -> String {
    let code = error.code.as_str();
    let mut message = format!("command failed: code={code} kind={:?}", error.kind);
    match code {
        "app.account.exists" => {
            message.push_str(
                "\nThat Google account is already connected. Run: unifs-cli account list",
            );
        }
        "provider.internal" => {
            message.push_str(
                "\nGoogle Drive rejected a vault setup step (permissions, API error, or folder layout).\n\
                 Restart the daemon with verbose logs and retry vault create:\n\
                 RUST_LOG=provider_gdrive=debug,app=debug cargo run -p daemon",
            );
        }
        "app.vault.exists" => {
            message.push_str("\nA vault already exists. Run: unifs-cli session state");
        }
        "app.vault.invalid_password" => {
            message.push_str("\nA vault was found, but the password did not match.");
        }
        "app.vault.not_found" => {
            message.push_str("\nNo vault was found for the connected account.");
        }
        _ => {}
    }
    message
}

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

pub fn wait_for_command_terminal_until_done(handle: &CommandHandle) -> Option<RequestEvent> {
    loop {
        match handle.event_receiver().recv_blocking() {
            Ok(event) if event.is_terminal() => return Some(event),
            Ok(_) => {}
            Err(_) => return None,
        }
    }
}

pub fn wait_for_query_result(
    handle: &QueryHandle,
    timeout: Duration,
) -> Result<QueryResult, QueryFailure> {
    let start = std::time::Instant::now();
    while start.elapsed() < timeout {
        match handle.try_receive() {
            Ok(Some(QueryReply::Ok(result))) => return Ok(result),
            Ok(Some(QueryReply::Failed(error))) => {
                return Err(QueryFailure::Failed(Box::new(error)));
            }
            Ok(None) => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return Err(QueryFailure::Closed),
        }
    }
    Err(QueryFailure::Timeout)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueryFailure {
    Failed(Box<ErrorDto>),
    Timeout,
    Closed,
}

impl QueryFailure {
    pub fn describe(&self, timeout_hint: &str) -> String {
        match self {
            Self::Failed(error) => format_query_error(error),
            Self::Timeout => timeout_hint.to_owned(),
            Self::Closed => "the daemon closed the connection before replying".to_owned(),
        }
    }
}

pub fn format_query_error(error: &ErrorDto) -> String {
    let code = error.code.as_str();
    let mut message = format!("query failed: code={code} kind={:?}", error.kind);
    match code {
        "app.vault.locked" => {
            message.push_str("\nThe vault is locked. Run: unifs-cli vault unlock <password>");
        }
        "app.node.not_found" => message.push_str("\nThe path does not exist in the vault."),
        _ => {}
    }
    message
}

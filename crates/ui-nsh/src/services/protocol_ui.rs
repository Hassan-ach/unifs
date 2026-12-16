use std::time::Duration;

use protocol::{
    CommandHandle, ErrorDto, GlobalEvent, OperationKind, OperationState, Query, QueryHandle,
    QueryReply, QueryResult, RequestEvent, SyncState,
};
use types::{ErrorKind, NodeId};
use uuid::Uuid;

use crate::services::daemon::DaemonClient;

const IPC_POLL_INTERVAL: Duration = Duration::from_millis(10);
const IPC_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructuredError {
    pub code: String,
    pub kind: ErrorKind,
    pub hint: &'static str,
}

impl StructuredError {
    pub fn message(&self) -> String {
        format!("{} ({})", self.hint, self.code)
    }
}

pub fn user_facing_error(error: &ErrorDto) -> String {
    match error.code.as_str() {
        "app.account.none_connected" => {
            "Connect Google Drive in Accounts before creating a vault.".to_owned()
        }
        "app.vault.exists" => {
            "A vault already exists on this device. Choose Refresh status in the header — \
             you should see the unlock screen."
                .to_owned()
        }
        _ => structured_error(error).message(),
    }
}

pub fn vault_root_id() -> NodeId {
    NodeId::from_uuid(Uuid::nil())
}

pub fn structured_error(error: &ErrorDto) -> StructuredError {
    StructuredError {
        code: error.code.as_str().to_owned(),
        kind: error.kind,
        hint: error_kind_hint(error.kind),
    }
}

pub fn error_kind_hint(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::Transient => "Temporary problem, try again",
        ErrorKind::RateLimited => "Too many requests, wait and retry",
        ErrorKind::AuthExpired => "Sign in again",
        ErrorKind::QuotaExceeded => "Storage quota exceeded",
        ErrorKind::NotFound => "Item not found",
        ErrorKind::Integrity => "Data integrity problem",
        ErrorKind::Conflict => "Conflict with another change",
        ErrorKind::UserActionRequired => "Check your input and try again",
        ErrorKind::Bug => "Unexpected error",
    }
}

pub fn operation_kind_label(kind: OperationKind) -> &'static str {
    match kind {
        OperationKind::ConnectAccount => "Connect account",
        OperationKind::DisconnectAccount => "Disconnect account",
        OperationKind::RemoveAccount => "Remove account",
        OperationKind::CreateVault => "Create vault",
        OperationKind::UnlockVault => "Unlock vault",
        OperationKind::UnlockWithRecoveryKey => "Recovery unlock",
        OperationKind::ChangePassword => "Change password",
        OperationKind::RegenerateRecoveryKeys => "Regenerate recovery keys",
        OperationKind::ConfirmRecoveryKeysSaved => "Confirm recovery keys",
        OperationKind::AcknowledgeRecoveryKeys => "Acknowledge recovery keys",
        OperationKind::RotateVaultKey => "Rotate vault key",
        OperationKind::UploadFiles => "Upload",
        OperationKind::DownloadFile => "Download",
        OperationKind::CreateFolder => "Create folder",
        OperationKind::Rename => "Rename",
        OperationKind::Move => "Move",
        OperationKind::Delete => "Delete",
        OperationKind::SetEncryptionDefault => "Encryption default",
        OperationKind::CancelOperation => "Cancel operation",
        OperationKind::LabelOperation => "Label operation",
    }
}

pub fn operation_state_label(state: OperationState) -> &'static str {
    match state {
        OperationState::Pending => "Pending",
        OperationState::Running => "Running",
        OperationState::Completed => "Completed",
        OperationState::Failed => "Failed",
        OperationState::Cancelled => "Cancelled",
    }
}

pub async fn await_terminal_command(handle: &CommandHandle) -> Result<RequestEvent, String> {
    let deadline = tokio::time::Instant::now() + IPC_TIMEOUT;
    loop {
        match handle.try_next_event() {
            Ok(Some(event)) if event.is_terminal() => return Ok(event),
            Ok(Some(_)) | Ok(None) => {}
            Err(_) => return Err("command event stream closed".to_owned()),
        }
        if tokio::time::Instant::now() >= deadline {
            return Err("Timed out waiting for the daemon to finish this action.".to_owned());
        }
        tokio::time::sleep(IPC_POLL_INTERVAL).await;
    }
}

async fn await_query_reply(handle: &QueryHandle) -> Result<QueryReply, String> {
    let deadline = tokio::time::Instant::now() + IPC_TIMEOUT;
    loop {
        match handle.try_receive() {
            Ok(Some(reply)) => return Ok(reply),
            Ok(None) => {}
            Err(_) => return Err("query reply channel closed".to_owned()),
        }
        if tokio::time::Instant::now() >= deadline {
            return Err("Timed out waiting for a daemon reply.".to_owned());
        }
        tokio::time::sleep(IPC_POLL_INTERVAL).await;
    }
}

pub fn global_event_summary(event: &GlobalEvent) -> String {
    match event {
        GlobalEvent::SyncStateChanged(changed) => {
            format!("Sync: {}", sync_state_label(changed.state))
        }
        GlobalEvent::AccountStatusChanged(changed) => {
            format!("Account {:?}: {:?}", changed.status, changed.role)
        }
        GlobalEvent::FileFlagged(flagged) => format!("File flagged: {:?}", flagged.reason),
        GlobalEvent::RecoveryStatusChanged(changed) => {
            format!("Recovery {}/{}", changed.copies_present, changed.copies_total)
        }
        GlobalEvent::VaultLocked => "Vault locked".to_owned(),
        GlobalEvent::VaultUnlocked(_) => "Vault unlocked".to_owned(),
        GlobalEvent::OperationProgress(progress) => {
            format!("{} in progress", operation_kind_label(progress.kind))
        }
    }
}

pub fn sync_state_label(state: SyncState) -> &'static str {
    match state {
        SyncState::Idle => "Idle",
        SyncState::Polling => "Polling",
        SyncState::Committing => "Committing",
        SyncState::PausedForRotation => "Paused for rotation",
        SyncState::Offline => "Offline",
        SyncState::Conflict => "Conflict",
    }
}

pub async fn fetch_session_report(
    client: &DaemonClient,
) -> Result<protocol::SessionStateReport, String> {
    let handle = client
        .query(Query::GetSessionState)
        .map_err(|e| format!("session query failed: {e}"))?;
    match await_query_reply(&handle).await? {
        QueryReply::Ok(QueryResult::SessionState(report)) => Ok(report),
        QueryReply::Failed(error) => Err(structured_error(&error).message()),
        _ => Err("unexpected session state reply".to_owned()),
    }
}

pub async fn run_query<T, F>(
    client: &DaemonClient,
    query: Query,
    map: F,
) -> Result<T, String>
where
    F: FnOnce(QueryResult) -> Result<T, String>,
{
    let handle = client.query(query).map_err(|e| format!("query failed: {e}"))?;
    match await_query_reply(&handle).await? {
        QueryReply::Ok(result) => map(result),
        QueryReply::Failed(error) => Err(structured_error(&error).message()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{ErrorCode, GlobalEvent};

    #[test]
    fn root_id_is_nil_uuid() {
        assert_eq!(vault_root_id(), NodeId::from_uuid(Uuid::nil()));
    }

    #[test]
    fn user_facing_error_maps_no_account() {
        let dto = ErrorDto::new(
            ErrorCode::new("app.account.none_connected").expect("code"),
            ErrorKind::UserActionRequired,
            protocol::ErrorContext::new(),
        );
        assert!(user_facing_error(&dto).contains("Google Drive"));
    }

    #[test]
    fn structured_error_includes_code_and_hint() {
        let dto = ErrorDto::new(
            ErrorCode::new("app.vault.locked").expect("code"),
            ErrorKind::UserActionRequired,
            protocol::ErrorContext::new(),
        );
        let structured = structured_error(&dto);
        assert_eq!(structured.code, "app.vault.locked");
        assert!(structured.message().contains("Check your input"));
    }

    #[test]
    fn operation_labels_cover_common_kinds() {
        assert_eq!(operation_kind_label(OperationKind::CreateFolder), "Create folder");
        assert_eq!(operation_state_label(OperationState::Failed), "Failed");
    }

    #[test]
    fn every_operation_kind_has_a_label() {
        for kind in [
            OperationKind::ConnectAccount,
            OperationKind::DisconnectAccount,
            OperationKind::RemoveAccount,
            OperationKind::CreateVault,
            OperationKind::UnlockVault,
            OperationKind::UnlockWithRecoveryKey,
            OperationKind::ChangePassword,
            OperationKind::RegenerateRecoveryKeys,
            OperationKind::ConfirmRecoveryKeysSaved,
            OperationKind::AcknowledgeRecoveryKeys,
            OperationKind::RotateVaultKey,
            OperationKind::UploadFiles,
            OperationKind::DownloadFile,
            OperationKind::CreateFolder,
            OperationKind::Rename,
            OperationKind::Move,
            OperationKind::Delete,
            OperationKind::SetEncryptionDefault,
            OperationKind::CancelOperation,
            OperationKind::LabelOperation,
        ] {
            assert!(!operation_kind_label(kind).is_empty());
        }
    }

    #[test]
    fn every_operation_state_has_a_label() {
        for state in [
            OperationState::Pending,
            OperationState::Running,
            OperationState::Completed,
            OperationState::Failed,
            OperationState::Cancelled,
        ] {
            assert!(!operation_state_label(state).is_empty());
        }
    }

    #[test]
    fn global_event_summary_is_human_readable() {
        let line = global_event_summary(&GlobalEvent::VaultLocked);
        assert_eq!(line, "Vault locked");
    }

    #[test]
    fn error_kind_hints_are_non_empty() {
        for kind in [
            ErrorKind::Transient,
            ErrorKind::RateLimited,
            ErrorKind::AuthExpired,
            ErrorKind::QuotaExceeded,
            ErrorKind::NotFound,
            ErrorKind::Integrity,
            ErrorKind::Conflict,
            ErrorKind::UserActionRequired,
            ErrorKind::Bug,
        ] {
            assert!(!error_kind_hint(kind).is_empty());
        }
    }
}
use protocol::{
    CommandHandle, ErrorDto, OperationKind, OperationState, Query, QueryReply, QueryResult,
    RequestEvent,
};
use types::{ErrorKind, NodeId};
use uuid::Uuid;

use crate::services::daemon::DaemonClient;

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
    let receiver = handle.event_receiver();
    loop {
        match receiver.recv().await {
            Ok(event) if event.is_terminal() => return Ok(event),
            Ok(_) => {}
            Err(_) => return Err("command event stream closed".to_owned()),
        }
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
    match handle.reply_receiver().recv().await {
        Ok(QueryReply::Ok(result)) => map(result),
        Ok(QueryReply::Failed(error)) => Err(structured_error(&error).message()),
        Err(_) => Err("query reply channel closed".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::ErrorCode;

    #[test]
    fn root_id_is_nil_uuid() {
        assert_eq!(vault_root_id(), NodeId::from_uuid(Uuid::nil()));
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
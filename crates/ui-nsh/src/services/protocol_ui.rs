#![cfg_attr(test, allow(clippy::expect_used))]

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
    if let Some(copy) = app_error_copy(error.code.as_str()) {
        return copy.to_owned();
    }
    let mut message = structured_error(error).message();
    if let Some(retry_after_ms) = error.context.retry_after_ms {
        message.push_str(&format!(" Retry after {retry_after_ms} ms."));
    }
    message
}

fn app_error_copy(code: &str) -> Option<&'static str> {
    Some(match code {
        "app.account.none_connected" => "Connect Google Drive in Accounts before creating a vault.",
        "app.account.exists" => "That Google account is already connected.",
        "app.account.not_found" => "That account is not in this vault.",
        "app.account.credential_missing" => "This account needs to be signed in again.",
        "app.account.not_disconnected" => {
            "Disconnect the account before removing it from the vault."
        }
        "app.account.master_disconnect_forbidden" => "The master account cannot be disconnected.",
        "app.account.master_move_unavailable" => "The master account cannot be moved right now.",
        "app.account.master_missing" => "This vault has no master account.",
        "app.vault.exists" => "A vault already exists on this device. Unlock it to continue.",
        "app.vault.not_found" => "No vault was found on this device.",
        "app.vault.locked" => "Unlock the vault to continue.",
        "app.vault.invalid_password" => "That password is not correct.",
        "app.vault.corrupt" => "The vault data on this device looks damaged.",
        "app.vault.too_large" => "That file is too large for this vault.",
        "app.vault.create_failed" => "The vault could not be created.",
        "app.envelope.conflict" => "Another change conflicted with this action.",
        "app.recovery.invalid_key" => "That recovery key is not valid.",
        "app.recovery.copy_missing" => "A recovery key copy is missing.",
        "app.recovery.copy_stale" => "Those recovery keys are out of date. Generate a new set.",
        "app.recovery.set_incomplete" => "The recovery key set is incomplete.",
        "app.operation.in_progress" => "Wait for the current operation to finish.",
        "app.operation.not_found" => "That operation is no longer available.",
        "app.operation.finished" => "That operation already finished.",
        "app.operation.cancelled" => "The operation was cancelled.",
        "app.provider.unsupported" => "This build only supports Google Drive.",
        "provider.internal" => {
            "Google Drive rejected a setup step. Check permissions and try again."
        }
        "app.file.read" => "The file could not be read.",
        "app.file.write" => "The file could not be written.",
        "app.file.not_found" => "That file was not found.",
        "app.node.not_file" => "That item is a folder, not a file.",
        "app.node.not_found" => "That item was not found.",
        "app.file.flagged" => "That file is flagged and cannot be used until it is repaired.",
        "app.sync.rebase_conflict" => "Sync paused because of a conflict.",
        "app.sync.paused" => "Sync is paused.",
        "app.sync.stale_key" => "The vault key changed. Unlock again, then retry.",
        "app.query.limit" => "The search is too broad. Narrow it and try again.",
        "app.browser.open" => "The browser could not be opened for sign-in.",
        "app.database.unavailable" => "Local vault storage is unavailable.",
        "app.config.provider" => "Storage provider configuration is missing.",
        "app.config.gdrive" => "Google Drive is not configured correctly.",
        "app.config.gdrive_missing" => "Google Drive is not configured.",
        "app.config.bus" => "The daemon could not start its command bus.",
        "app.runtime.start" => "The daemon runtime failed to start.",
        "app.error.code_invalid" => "The daemon returned an invalid error.",
        _ => return None,
    })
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
    let handle =
        client.query(Query::GetSessionState).map_err(|e| format!("session query failed: {e}"))?;
    match await_query_reply(&handle).await? {
        QueryReply::Ok(QueryResult::SessionState(report)) => Ok(report),
        QueryReply::Failed(error) => Err(user_facing_error(&error)),
        _ => Err("unexpected session state reply".to_owned()),
    }
}

pub async fn run_query<T, F>(client: &DaemonClient, query: Query, map: F) -> Result<T, String>
where
    F: FnOnce(QueryResult) -> Result<T, String>,
{
    let handle = client.query(query).map_err(|e| format!("query failed: {e}"))?;
    match await_query_reply(&handle).await? {
        QueryReply::Ok(result) => map(result),
        QueryReply::Failed(error) => Err(user_facing_error(&error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{ErrorCode, ErrorContext, GlobalEvent};

    #[test]
    fn root_id_is_nil_uuid() {
        assert_eq!(vault_root_id(), NodeId::from_uuid(Uuid::nil()));
    }

    fn dto(code: &str) -> ErrorDto {
        ErrorDto::new(
            ErrorCode::new(code).expect("code"),
            ErrorKind::UserActionRequired,
            ErrorContext::new(),
        )
    }

    #[test]
    fn user_facing_error_maps_no_account() {
        assert!(user_facing_error(&dto("app.account.none_connected")).contains("Google Drive"));
    }

    #[test]
    fn user_facing_error_maps_vault_and_auth_failures() {
        assert!(user_facing_error(&dto("app.vault.invalid_password")).contains("password"));
        assert!(user_facing_error(&dto("app.vault.locked")).contains("Unlock"));
        assert!(user_facing_error(&dto("app.account.exists")).contains("already connected"));
        assert!(user_facing_error(&dto("app.recovery.invalid_key")).contains("recovery key"));
    }

    #[test]
    fn user_facing_error_covers_every_app_code() {
        for code in [
            "app.account.none_connected",
            "app.account.exists",
            "app.account.not_found",
            "app.account.credential_missing",
            "app.account.not_disconnected",
            "app.account.master_disconnect_forbidden",
            "app.account.master_move_unavailable",
            "app.account.master_missing",
            "app.vault.exists",
            "app.vault.not_found",
            "app.vault.locked",
            "app.vault.invalid_password",
            "app.vault.corrupt",
            "app.vault.too_large",
            "app.vault.create_failed",
            "app.envelope.conflict",
            "app.recovery.invalid_key",
            "app.recovery.copy_missing",
            "app.recovery.copy_stale",
            "app.recovery.set_incomplete",
            "app.operation.in_progress",
            "app.operation.not_found",
            "app.operation.finished",
            "app.operation.cancelled",
            "app.provider.unsupported",
            "provider.internal",
            "app.file.read",
            "app.file.write",
            "app.file.not_found",
            "app.node.not_file",
            "app.node.not_found",
            "app.file.flagged",
            "app.sync.rebase_conflict",
            "app.sync.paused",
            "app.sync.stale_key",
            "app.query.limit",
            "app.browser.open",
            "app.database.unavailable",
            "app.config.provider",
            "app.config.gdrive",
            "app.config.gdrive_missing",
            "app.config.bus",
            "app.runtime.start",
            "app.error.code_invalid",
        ] {
            let message = user_facing_error(&dto(code));
            assert!(!message.is_empty(), "{code}");
            assert!(!message.contains("Temporary problem"), "{code}: {message}");
        }
    }

    #[test]
    fn unknown_error_keeps_kind_hint_and_retry() {
        let mut error = dto("storage.upload.checksum_mismatch");
        error.kind = ErrorKind::Integrity;
        error.context.retry_after_ms = Some(1500);
        let message = user_facing_error(&error);
        assert!(message.contains("Data integrity problem"));
        assert!(message.contains("1500"));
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

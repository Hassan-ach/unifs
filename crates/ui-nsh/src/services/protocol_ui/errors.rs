use protocol::ErrorDto;
use types::ErrorKind;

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
        "app.vault.not_found" => "No vault was found for the connected account.",
        "app.vault.locked" => "Unlock the vault to continue.",
        "app.vault.invalid_password" => "A vault was found, but that password is not correct.",
        "app.vault.password_required" => "Enter a vault password. It cannot be empty.",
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

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{ErrorCode, ErrorContext};
    use types::ErrorKind;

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
        let invalid_password = user_facing_error(&dto("app.vault.invalid_password"));
        assert!(invalid_password.contains("vault was found"));
        assert!(invalid_password.contains("password"));
        let not_found = user_facing_error(&dto("app.vault.not_found"));
        assert!(not_found.contains("connected account"));
        assert!(!not_found.contains("on this device"));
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
            "app.vault.password_required",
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
        let not_found = user_facing_error(&dto("app.vault.not_found"));
        let invalid_password = user_facing_error(&dto("app.vault.invalid_password"));
        assert_ne!(not_found, invalid_password);
        assert!(invalid_password.contains("vault was found"), "{invalid_password}");
        assert!(not_found.contains("connected account"), "{not_found}");
        assert!(!not_found.contains("on this device"), "{not_found}");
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
        let error = dto("app.vault.locked");
        let structured = structured_error(&error);
        assert_eq!(structured.code, "app.vault.locked");
        assert!(structured.message().contains("Check your input"));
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

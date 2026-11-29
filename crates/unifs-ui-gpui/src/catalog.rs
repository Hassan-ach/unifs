use unifs_protocol::ErrorDto;
use unifs_types::ErrorKind;

pub const GENERIC_MESSAGE: &str =
    "Something went wrong. Try again, and restart the app if the problem continues.";

#[cfg(test)]
const KNOWN_CODES: &[&str] = &[
    "protocol.error_code.invalid",
    "protocol.context_token.invalid",
    "protocol.progress_rate.invalid",
    "protocol.bus.command.full",
    "protocol.bus.command.closed",
    "protocol.bus.query.full",
    "protocol.bus.query.closed",
    "protocol.bus.query.reply_closed",
    "protocol.bus.query.stream_closed",
    "protocol.bus.request_stream.closed",
    "protocol.bus.event_stream.closed",
    "protocol.bus.event_stream.overflowed",
    "app.config.provider",
    "app.config.gdrive",
    "app.config.gdrive_missing",
    "app.config.bus",
    "app.runtime.start",
    "app.vault.exists",
    "app.vault.not_found",
    "app.vault.locked",
    "app.vault.invalid_password",
    "app.vault.corrupt",
    "app.vault.create_failed",
    "app.envelope.conflict",
    "app.recovery.invalid_key",
    "app.recovery.copy_missing",
    "app.recovery.copy_stale",
    "app.recovery.set_incomplete",
    "app.account.none_connected",
    "app.account.master_missing",
    "app.account.not_found",
    "app.account.exists",
    "app.account.credential_missing",
    "app.account.not_disconnected",
    "app.account.master_move_unavailable",
    "app.operation.in_progress",
    "app.operation.not_found",
    "app.operation.finished",
    "app.operation.cancelled",
    "app.provider.unsupported",
    "app.file.read",
    "app.file.write",
    "app.file.not_found",
    "app.file.flagged",
    "app.node.not_file",
    "app.node.not_found",
    "app.sync.rebase_conflict",
    "app.sync.paused",
    "app.sync.stale_key",
    "app.query.limit",
    "app.browser.open",
    "app.error.code_invalid",
    "ui.identifiers.exhausted",
    "ui.dialogs.failed",
    "provider.quota_exceeded",
    "provider.daily_limit",
    "ui.clock.failed",
];

const ENGINE_NAMESPACES: &[&str] = &[
    "types",
    "support",
    "vfs",
    "storage",
    "crypto",
    "vault",
    "sync",
    "db",
    "media",
    "credstore",
    "oauth",
    "provider",
];

pub fn message_for(error: &ErrorDto) -> &'static str {
    message_for_code(error.code.as_str())
        .or_else(|| namespace_message(error.code.as_str()))
        .unwrap_or_else(|| kind_message(error.kind))
}

pub fn message_for_code(code: &str) -> Option<&'static str> {
    Some(match code {
        "protocol.error_code.invalid" => "The app built an invalid error code. Restart the app.",
        "protocol.context_token.invalid" => {
            "The app built an invalid error detail. Restart the app."
        }
        "protocol.progress_rate.invalid" => {
            "The progress setting is outside the supported range. Choose a value between 1 and 1000."
        }
        "protocol.bus.command.full" => {
            "The app is still finishing earlier work. Try again in a moment."
        }
        "protocol.bus.command.closed" => {
            "The core stopped accepting commands. Restart the app."
        }
        "protocol.bus.query.full" => "The app is still reading earlier data. Try again in a moment.",
        "protocol.bus.query.closed" => "The core stopped answering queries. Restart the app.",
        "protocol.bus.query.reply_closed" => {
            "A data request was abandoned before it finished. Try again."
        }
        "protocol.bus.query.stream_closed" => {
            "A data request ended without a reply. Restart the app."
        }
        "protocol.bus.request_stream.closed" => {
            "An operation ended without a result. Restart the app."
        }
        "protocol.bus.event_stream.closed" => {
            "The app stopped receiving updates. Restart the app."
        }
        "protocol.bus.event_stream.overflowed" => {
            "Some updates were missed, so the view was refreshed."
        }
        "app.config.provider" => {
            "No storage provider is configured. Check the app configuration and restart."
        }
        "app.config.gdrive" => {
            "Google Drive is not configured correctly. Check the app configuration and restart."
        }
        "app.config.gdrive_missing" => {
            "Google Drive is not configured on this device. Add the client id and secret to config.toml and restart."
        }
        "app.config.bus" => {
            "The app's internal channels could not be created. Check the app configuration and restart."
        }
        "app.runtime.start" => "The core could not start. Restart the app.",
        "app.vault.exists" => "A vault already exists on these accounts.",
        "app.vault.not_found" => {
            "No vault was found. Check that the right account is connected, then try again."
        }
        "app.vault.locked" => "Unlock the vault first.",
        "app.vault.invalid_password" => "That password is not correct.",
        "app.vault.corrupt" => {
            "The vault data could not be verified. Try again, or restore from a recovery key."
        }
        "app.vault.create_failed" => {
            "The vault could not be created. Check your connection and try again."
        }
        "app.envelope.conflict" => {
            "Another device changed the vault at the same time. Try again."
        }
        "app.recovery.invalid_key" => "That recovery key is not valid. Check it and try again.",
        "app.recovery.copy_missing" => {
            "The recovery copy for this key is missing. Try another recovery key."
        }
        "app.recovery.copy_stale" => {
            "This recovery key belongs to an older vault state. Try a newer key."
        }
        "app.recovery.set_incomplete" => {
            "The recovery set is incomplete. Generate new recovery keys from Security."
        }
        "app.account.none_connected" => "Connect a storage account first.",
        "app.account.master_missing" => {
            "The master account is missing. Reconnect it, or remove it to move the vault."
        }
        "app.account.not_found" => "That account is no longer connected.",
        "app.account.exists" => "That account is already connected.",
        "app.account.credential_missing" => {
            "This account needs to be connected again before the vault can continue."
        }
        "app.account.not_disconnected" => "Only a disconnected account can be removed.",
        "app.account.master_move_unavailable" => {
            "The vault cannot move because no other account can take it."
        }
        "app.operation.in_progress" => {
            "Another operation is already running. Wait for it to finish, then try again."
        }
        "app.operation.not_found" => "That operation is no longer known. Refresh the view.",
        "app.operation.finished" => "That operation already finished.",
        "app.operation.cancelled" => "The operation was cancelled.",
        "app.provider.unsupported" => "This provider is not supported.",
        "app.file.read" => "The file could not be read. Check that it still exists.",
        "app.file.write" => "The file could not be written. Check the destination and try again.",
        "app.file.not_found" => "That file was not found.",
        "app.file.flagged" => {
            "This file was flagged because its stored data did not match. Re-upload it to repair it."
        }
        "app.node.not_file" => "That item is not a file.",
        "app.node.not_found" => "That item was not found. Refresh the view.",
        "app.sync.rebase_conflict" => {
            "Another device changed the same item. Review the latest version and try again."
        }
        "app.sync.paused" => "Synchronization is paused while the vault key rotates.",
        "app.sync.stale_key" => {
            "This session uses an older vault key. Lock and unlock the vault, then try again."
        }
        "app.query.limit" => "The search limit must be between 1 and 1000.",
        "app.browser.open" => "The sign-in page could not be opened in a browser.",
        "app.error.code_invalid" => "The app could not report this failure. Restart the app.",
        "ui.identifiers.exhausted" => {
            "The app could not create a request identifier. Try again."
        }
        "ui.dialogs.failed" => "The file chooser could not be opened. Try again.",
        "provider.quota_exceeded" => {
            "The Google account is full. Free space in Google Drive or connect another account."
        }
        "provider.daily_limit" => {
            "The app has reached Google Drive's daily request limit. It will retry later."
        }
        "ui.clock.failed" => "The system time could not be read. Try again.",
        _ => return None,
    })
}

pub fn namespace_message(code: &str) -> Option<&'static str> {
    let namespace = code.split('.').next()?;
    if !ENGINE_NAMESPACES.contains(&namespace) {
        return None;
    }
    Some(match namespace {
        "types" | "support" => "The app could not validate a stored value. Restart the app.",
        "vfs" => "The vault tree could not apply that change.",
        "storage" => "The file could not be stored or retrieved. Check your accounts and try again.",
        "crypto" => "The encrypted data could not be verified. Try again, or restore from a recovery key.",
        "vault" => "The vault data could not be read safely. Try again, or restore from a recovery key.",
        "sync" => "Synchronization could not finish. Check your connection and try again.",
        "db" => "The local index could not be read or updated. Restart the app.",
        "media" => "The media information could not be read for this file.",
        "credstore" => "The system credential store is unavailable. Check the system keyring.",
        "oauth" => "Sign-in could not be completed. Try connecting the account again.",
        "provider" => "The storage provider could not complete the request. Check your connection and try again.",
        _ => return None,
    })
}

pub fn kind_message(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::Transient => "The request did not finish. Check your connection and try again.",
        ErrorKind::RateLimited => {
            "The provider is rate limiting requests. Wait a moment, then try again."
        }
        ErrorKind::AuthExpired => "The account sign-in expired. Reconnect the account.",
        ErrorKind::QuotaExceeded => {
            "The account is out of space. Free space or connect another account."
        }
        ErrorKind::NotFound => "That item was not found. Refresh the view.",
        ErrorKind::Integrity => {
            "The data could not be verified. Try again, or restore from a recovery key."
        }
        ErrorKind::Conflict => "Another device changed the same item. Refresh and try again.",
        ErrorKind::UserActionRequired => "This action needs your attention before it can continue.",
        ErrorKind::Bug => "The app hit an internal error. Restart the app.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unifs_protocol::{ErrorCode, ErrorContext};

    fn dto(code: &str, kind: ErrorKind) -> ErrorDto {
        ErrorDto::new(ErrorCode::new(code).expect("valid code"), kind, ErrorContext::new())
    }

    #[test]
    fn every_protocol_app_and_ui_code_has_a_specific_message() {
        for code in KNOWN_CODES {
            let message = message_for_code(code).unwrap_or_else(|| panic!("no message for {code}"));
            assert!(!message.is_empty(), "empty message for {code}");
        }
    }

    #[test]
    fn drive_quota_messages_distinguish_a_full_account_from_the_daily_limit() {
        let full = message_for_code("provider.quota_exceeded").expect("quota message");
        assert!(full.contains("account is full"), "{full}");
        let daily = message_for_code("provider.daily_limit").expect("daily message");
        assert!(daily.contains("daily"), "{daily}");
        assert!(!daily.contains("account is full"), "{daily}");
    }

    #[test]
    fn specific_messages_are_plain_sentences() {
        for code in KNOWN_CODES {
            let message = message_for_code(code).expect("catalog entry");
            assert!(message.ends_with('.'), "message for {code} does not end with a full stop");
            assert!(!message.contains('`'), "message for {code} contains a code span");
            assert!(
                !message.contains("provider returned"),
                "message for {code} quotes provider text"
            );
            assert!(!message.contains(code), "message for {code} repeats its code");
        }
    }

    #[test]
    fn every_kind_has_a_distinct_fallback() {
        let kinds = [
            ErrorKind::Transient,
            ErrorKind::RateLimited,
            ErrorKind::AuthExpired,
            ErrorKind::QuotaExceeded,
            ErrorKind::NotFound,
            ErrorKind::Integrity,
            ErrorKind::Conflict,
            ErrorKind::UserActionRequired,
            ErrorKind::Bug,
        ];
        let mut messages = Vec::new();
        for kind in kinds {
            let message = kind_message(kind);
            assert!(!message.is_empty());
            assert!(message.ends_with('.'));
            assert!(!messages.contains(&message), "duplicate fallback for {kind:?}");
            messages.push(message);
        }
    }

    #[test]
    fn every_engine_namespace_has_a_message_and_unknown_names_do_not() {
        for namespace in ENGINE_NAMESPACES {
            let code = format!("{namespace}.something.bad");
            assert!(namespace_message(&code).is_some(), "no namespace message for {namespace}");
        }
        assert!(namespace_message("unknown.something").is_none());
        assert!(namespace_message("nothing").is_none());
    }

    #[test]
    fn an_unknown_code_falls_back_to_the_kind_message() {
        let error = dto("future.code.from_a_newer_core", ErrorKind::QuotaExceeded);
        assert_eq!(message_for(&error), kind_message(ErrorKind::QuotaExceeded));
    }

    #[test]
    fn an_engine_code_uses_its_namespace_before_the_kind() {
        let error = dto("vault.integrity.binding", ErrorKind::Integrity);
        assert_eq!(message_for(&error), namespace_message("vault").expect("namespace"));
        assert_ne!(message_for(&error), kind_message(ErrorKind::Integrity));
    }

    #[test]
    fn a_specific_code_wins_over_namespace_and_kind() {
        let error = dto("app.vault.invalid_password", ErrorKind::UserActionRequired);
        assert_eq!(message_for(&error), "That password is not correct.");
    }

    #[test]
    fn known_codes_are_unique() {
        let mut sorted = KNOWN_CODES.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), KNOWN_CODES.len());
    }

    #[test]
    fn the_generic_message_is_available_and_plain() {
        assert!(GENERIC_MESSAGE.ends_with('.'));
        assert!(!GENERIC_MESSAGE.is_empty());
    }
}

use super::*;

fn request() -> RequestId {
    RequestId::parse_str("11111111-1111-4111-8111-111111111111").unwrap()
}

fn check(error: AppError, code: &str, kind: ErrorKind) {
    assert_eq!(error.code(), code);
    assert_eq!(error.kind(), kind);
    assert_eq!(format!("{error:?}"), code);
    let dto = error.to_dto(Some(request()), None);
    assert_eq!(dto.code.as_str(), code);
    assert_eq!(dto.kind, kind);
    assert_eq!(dto.context.request_id, Some(request()));
}

#[test]
fn application_errors_have_stable_codes_and_kinds() {
    use ErrorKind::*;
    check(AppError::MissingProvider, "app.config.provider", UserActionRequired);
    check(AppError::InvalidGDrive, "app.config.gdrive", UserActionRequired);
    check(AppError::GdriveNotConfigured, "app.config.gdrive_missing", UserActionRequired);
    check(AppError::InvalidBus, "app.config.bus", UserActionRequired);
    check(AppError::PersistenceUnavailable, "app.database.unavailable", Bug);
    check(AppError::RuntimeStart, "app.runtime.start", Bug);
    check(AppError::VaultExists, "app.vault.exists", Conflict);
    check(AppError::VaultNotFound, "app.vault.not_found", NotFound);
    check(AppError::VaultLocked, "app.vault.locked", UserActionRequired);
    check(AppError::InvalidPassword, "app.vault.invalid_password", UserActionRequired);
    check(AppError::VaultCorrupt, "app.vault.corrupt", Integrity);
    check(AppError::VaultTooLarge, "app.vault.too_large", Integrity);
    check(AppError::VaultCreateFailed, "app.vault.create_failed", Bug);
    check(AppError::EnvelopeConflict, "app.envelope.conflict", Conflict);
    check(AppError::RecoveryInvalidKey, "app.recovery.invalid_key", UserActionRequired);
    check(AppError::RecoveryCopyMissing, "app.recovery.copy_missing", NotFound);
    check(AppError::RecoveryCopyStale, "app.recovery.copy_stale", UserActionRequired);
    check(AppError::RecoverySetIncomplete, "app.recovery.set_incomplete", UserActionRequired);
    check(AppError::NoAccount, "app.account.none_connected", UserActionRequired);
    check(AppError::MasterMissing, "app.account.master_missing", UserActionRequired);
    check(AppError::AccountNotFound, "app.account.not_found", NotFound);
    check(AppError::AccountExists, "app.account.exists", Conflict);
    check(AppError::CredentialMissing, "app.account.credential_missing", UserActionRequired);
    check(AppError::AccountNotDisconnected, "app.account.not_disconnected", Conflict);
    check(AppError::MasterDisconnectForbidden, "app.account.master_disconnect_forbidden", Conflict);
    check(
        AppError::MasterMoveUnavailable,
        "app.account.master_move_unavailable",
        UserActionRequired,
    );
    check(AppError::OperationInProgress, "app.operation.in_progress", Conflict);
    check(AppError::UnsupportedProvider, "app.provider.unsupported", UserActionRequired);
    check(AppError::FileRead, "app.file.read", Transient);
    check(AppError::FileWrite, "app.file.write", Transient);
    check(AppError::FileNotFound, "app.file.not_found", NotFound);
    check(AppError::NodeNotFile, "app.node.not_file", NotFound);
    check(AppError::NodeNotFound, "app.node.not_found", NotFound);
    check(AppError::FileFlagged, "app.file.flagged", Integrity);
    check(AppError::OperationNotFound, "app.operation.not_found", NotFound);
    check(AppError::OperationFinished, "app.operation.finished", Conflict);
    check(AppError::OperationCancelled, "app.operation.cancelled", UserActionRequired);
    check(AppError::RebaseConflict, "app.sync.rebase_conflict", Conflict);
    check(AppError::SyncPaused, "app.sync.paused", Conflict);
    check(AppError::SyncStaleKey, "app.sync.stale_key", UserActionRequired);
    check(AppError::QueryLimit, "app.query.limit", UserActionRequired);
    check(AppError::BrowserOpen, "app.browser.open", UserActionRequired);
    check(AppError::InvalidErrorCode, "app.error.code_invalid", Bug);
}

#[test]
fn engine_errors_pass_their_code_kind_and_retry_context_through() {
    use ErrorKind::*;
    check(
        AppError::Protocol(ProtocolError::CommandBusFull),
        "protocol.bus.command.full",
        Transient,
    );
    check(
        AppError::Storage(storage::Error::InsufficientSpace { required: 10, available: 4 }),
        "storage.placement.insufficient_space",
        QuotaExceeded,
    );
    check(AppError::Vfs(vfs::Error::NodeNotFound), "vfs.node.not_found", NotFound);
    check(
        AppError::CredStore(credstore::Error::unavailable()),
        "credstore.unavailable",
        UserActionRequired,
    );
    check(
        AppError::Support(support::Error::invalid_timestamp()),
        "support.clock.invalid_timestamp",
        Bug,
    );
    let provider = AppError::Provider(provider_api::Error::rate_limited(Some(900)));
    assert_eq!(provider.retry_after_ms(), Some(900));
    let dto = provider.to_dto(Some(request()), None);
    assert_eq!(dto.context.retry_after_ms, Some(900));
    assert_eq!(dto.kind, RateLimited);
    let vault = AppError::VaultCorrupt.to_dto(None, None);
    assert_eq!(vault.context.request_id, None);
    assert_eq!(vault.context.vault_id, None);
}

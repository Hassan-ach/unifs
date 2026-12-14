use std::fmt;

use protocol::{ContextToken, ErrorCode, ErrorContext, ErrorDto, ProtocolError};
use types::{ErrorKind, RequestId, VaultId};

#[derive(thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Database(#[from] db::Error),
    #[error("{0}")]
    Vault(#[from] vault::Error),
    #[error("{0}")]
    Crypto(#[from] crypto::Error),
    #[error("{0}")]
    Storage(#[from] storage::Error),
    #[error("{0}")]
    Sync(#[from] sync::Error),
    #[error("{0}")]
    Vfs(#[from] vfs::Error),
    #[error("{0}")]
    Media(#[from] media::Error),
    #[error("{0}")]
    Provider(#[from] provider_api::Error),
    #[error("{0}")]
    CredStore(#[from] credstore::Error),
    #[error("{0}")]
    Support(#[from] support::Error),
    #[error("{0}")]
    Types(#[from] types::Error),
    #[error("{0}")]
    Protocol(#[from] ProtocolError),
    #[error("app.config.provider")]
    MissingProvider,
    #[error("app.config.gdrive")]
    InvalidGDrive,
    #[error("app.config.gdrive_missing")]
    GdriveNotConfigured,
    #[error("app.database.unavailable")]
    PersistenceUnavailable,
    #[error("app.config.bus")]
    InvalidBus,
    #[error("app.runtime.start")]
    RuntimeStart,
    #[error("app.vault.exists")]
    VaultExists,
    #[error("app.vault.not_found")]
    VaultNotFound,
    #[error("app.vault.locked")]
    VaultLocked,
    #[error("app.vault.invalid_password")]
    InvalidPassword,
    #[error("app.vault.corrupt")]
    VaultCorrupt,
    #[error("app.vault.too_large")]
    VaultTooLarge,
    #[error("app.vault.create_failed")]
    VaultCreateFailed,
    #[error("app.envelope.conflict")]
    EnvelopeConflict,
    #[error("app.recovery.invalid_key")]
    RecoveryInvalidKey,
    #[error("app.recovery.copy_missing")]
    RecoveryCopyMissing,
    #[error("app.recovery.copy_stale")]
    RecoveryCopyStale,
    #[error("app.recovery.set_incomplete")]
    RecoverySetIncomplete,
    #[error("app.account.none_connected")]
    NoAccount,
    #[error("app.account.master_missing")]
    MasterMissing,
    #[error("app.account.not_found")]
    AccountNotFound,
    #[error("app.account.exists")]
    AccountExists,
    #[error("app.account.credential_missing")]
    CredentialMissing,
    #[error("app.account.not_disconnected")]
    AccountNotDisconnected,
    #[error("app.account.master_disconnect_forbidden")]
    MasterDisconnectForbidden,
    #[error("app.account.master_move_unavailable")]
    MasterMoveUnavailable,
    #[error("app.operation.in_progress")]
    OperationInProgress,
    #[error("app.provider.unsupported")]
    UnsupportedProvider,
    #[error("app.file.read")]
    FileRead,
    #[error("app.file.write")]
    FileWrite,
    #[error("app.file.not_found")]
    FileNotFound,
    #[error("app.node.not_file")]
    NodeNotFile,
    #[error("app.node.not_found")]
    NodeNotFound,
    #[error("app.file.flagged")]
    FileFlagged,
    #[error("app.operation.not_found")]
    OperationNotFound,
    #[error("app.operation.finished")]
    OperationFinished,
    #[error("app.operation.cancelled")]
    OperationCancelled,
    #[error("app.sync.rebase_conflict")]
    RebaseConflict,
    #[error("app.sync.paused")]
    SyncPaused,
    #[error("app.sync.stale_key")]
    SyncStaleKey,
    #[error("app.query.limit")]
    QueryLimit,
    #[error("app.browser.open")]
    BrowserOpen,
    #[error("app.error.code_invalid")]
    InvalidErrorCode,
}

impl AppError {
    pub fn code(&self) -> &str {
        match self {
            Self::Database(error) => error.code(),
            Self::Vault(error) => error.code(),
            Self::Crypto(error) => error.code(),
            Self::Storage(error) => error.code(),
            Self::Sync(error) => error.code(),
            Self::Vfs(error) => error.code(),
            Self::Media(error) => error.code(),
            Self::Provider(error) => error.code(),
            Self::CredStore(error) => error.code(),
            Self::Support(error) => error.code(),
            Self::Types(error) => error.error_code(),
            Self::Protocol(error) => error.code(),
            Self::MissingProvider => "app.config.provider",
            Self::InvalidGDrive => "app.config.gdrive",
            Self::GdriveNotConfigured => "app.config.gdrive_missing",
            Self::PersistenceUnavailable => "app.database.unavailable",
            Self::InvalidBus => "app.config.bus",
            Self::RuntimeStart => "app.runtime.start",
            Self::VaultExists => "app.vault.exists",
            Self::VaultNotFound => "app.vault.not_found",
            Self::VaultLocked => "app.vault.locked",
            Self::InvalidPassword => "app.vault.invalid_password",
            Self::VaultCorrupt => "app.vault.corrupt",
            Self::VaultTooLarge => "app.vault.too_large",
            Self::VaultCreateFailed => "app.vault.create_failed",
            Self::EnvelopeConflict => "app.envelope.conflict",
            Self::RecoveryInvalidKey => "app.recovery.invalid_key",
            Self::RecoveryCopyMissing => "app.recovery.copy_missing",
            Self::RecoveryCopyStale => "app.recovery.copy_stale",
            Self::RecoverySetIncomplete => "app.recovery.set_incomplete",
            Self::NoAccount => "app.account.none_connected",
            Self::MasterMissing => "app.account.master_missing",
            Self::AccountNotFound => "app.account.not_found",
            Self::AccountExists => "app.account.exists",
            Self::CredentialMissing => "app.account.credential_missing",
            Self::AccountNotDisconnected => "app.account.not_disconnected",
            Self::MasterDisconnectForbidden => "app.account.master_disconnect_forbidden",
            Self::MasterMoveUnavailable => "app.account.master_move_unavailable",
            Self::OperationInProgress => "app.operation.in_progress",
            Self::UnsupportedProvider => "app.provider.unsupported",
            Self::FileRead => "app.file.read",
            Self::FileWrite => "app.file.write",
            Self::FileNotFound => "app.file.not_found",
            Self::NodeNotFile => "app.node.not_file",
            Self::NodeNotFound => "app.node.not_found",
            Self::FileFlagged => "app.file.flagged",
            Self::OperationNotFound => "app.operation.not_found",
            Self::OperationFinished => "app.operation.finished",
            Self::OperationCancelled => "app.operation.cancelled",
            Self::RebaseConflict => "app.sync.rebase_conflict",
            Self::SyncPaused => "app.sync.paused",
            Self::SyncStaleKey => "app.sync.stale_key",
            Self::QueryLimit => "app.query.limit",
            Self::BrowserOpen => "app.browser.open",
            Self::InvalidErrorCode => "app.error.code_invalid",
        }
    }

    pub fn kind(&self) -> ErrorKind {
        match self {
            Self::Database(error) => error.kind(),
            Self::Vault(error) => error.stable_kind(),
            Self::Crypto(error) => error.stable_kind(),
            Self::Storage(error) => error.stable_kind(),
            Self::Sync(error) => error.stable_kind(),
            Self::Vfs(error) => error.kind(),
            Self::Media(error) => error.kind(),
            Self::Provider(error) => provider_api::error_kind_of(error),
            Self::CredStore(error) => error.kind(),
            Self::Support(error) => error.stable_kind(),
            Self::Types(error) => error.error_kind(),
            Self::Protocol(error) => error.kind(),
            Self::MissingProvider
            | Self::InvalidGDrive
            | Self::GdriveNotConfigured
            | Self::InvalidBus
            | Self::VaultLocked
            | Self::InvalidPassword
            | Self::RecoveryInvalidKey
            | Self::RecoveryCopyStale
            | Self::RecoverySetIncomplete
            | Self::NoAccount
            | Self::CredentialMissing
            | Self::MasterMissing
            | Self::MasterMoveUnavailable
            | Self::UnsupportedProvider
            | Self::OperationCancelled
            | Self::QueryLimit
            | Self::BrowserOpen
            | Self::SyncStaleKey => ErrorKind::UserActionRequired,
            Self::RuntimeStart
            | Self::VaultCreateFailed
            | Self::InvalidErrorCode
            | Self::PersistenceUnavailable => ErrorKind::Bug,
            Self::VaultExists
            | Self::EnvelopeConflict
            | Self::AccountExists
            | Self::AccountNotDisconnected
            | Self::MasterDisconnectForbidden
            | Self::OperationFinished
            | Self::OperationInProgress
            | Self::RebaseConflict
            | Self::SyncPaused => ErrorKind::Conflict,
            Self::VaultNotFound
            | Self::RecoveryCopyMissing
            | Self::AccountNotFound
            | Self::FileNotFound
            | Self::NodeNotFound
            | Self::NodeNotFile
            | Self::OperationNotFound => ErrorKind::NotFound,
            Self::VaultCorrupt | Self::VaultTooLarge | Self::FileFlagged => ErrorKind::Integrity,
            Self::FileRead | Self::FileWrite => ErrorKind::Transient,
        }
    }

    pub fn retry_after_ms(&self) -> Option<u64> {
        match self {
            Self::Storage(error) => error.retry_after_ms(),
            Self::Provider(error) => provider_api::retry_after_ms(error),
            _ => None,
        }
    }

    pub fn to_dto(&self, request_id: Option<RequestId>, vault_id: Option<VaultId>) -> ErrorDto {
        let mut context = ErrorContext::new();
        if let Some(request_id) = request_id {
            context = context.with_request_id(request_id);
        }
        if let Some(retry_after_ms) = self.retry_after_ms() {
            context = context.with_retry_after_ms(retry_after_ms);
        }
        if let Some(vault_id) = vault_id {
            context = context.with_vault_id(vault_id);
        }
        if let Ok(token) = ContextToken::new("request") {
            context = context.with_field(token);
        }
        match ErrorCode::new(self.code().to_owned()) {
            Ok(code) => ErrorDto::new(code, self.kind(), context),
            Err(_) => ErrorDto::from_protocol_error(ProtocolError::InvalidErrorCode),
        }
    }
}

impl fmt::Debug for AppError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.code())
    }
}

#[cfg(test)]
mod tests;

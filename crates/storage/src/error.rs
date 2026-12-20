use provider_api::CancelFlag;
use support::ErrorKindOf;
use types::ErrorKind;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("storage.placement.insufficient_space")]
    InsufficientSpace { required: u64, available: u64 },
    #[error("storage.placement.overflow")]
    PlacementOverflow,
    #[error("storage.plan.invalid_layout")]
    InvalidLayout,
    #[error("storage.journal.invalid_transition")]
    InvalidTransition { state: &'static str, event: &'static str },
    #[error("storage.journal.missing")]
    JournalMissing,
    #[error("storage.journal.store")]
    JournalStore,
    #[error("storage.reservation.store")]
    ReservationStore,
    #[error("storage.reservation.overflow")]
    ReservationOverflow,
    #[error("storage.provider.missing")]
    MissingProvider { account_id: types::AccountId },
    #[error("storage.commit.failed")]
    CommitFailed,
    #[error("storage.crypto.key_missing")]
    MissingKey,
    #[error("storage.crypto.stored_size")]
    StoredSizeMismatch { expected: u64, actual: u64 },
    #[error("storage.verify.provider_size")]
    ProviderSizeMismatch { expected: u64, actual: u64 },
    #[error("storage.verify.checksum")]
    ChecksumMismatch,
    #[error("storage.verify.app_hash")]
    AppHashMismatch,
    #[error("storage.verify.metadata")]
    MetadataMismatch,
    #[error("storage.verify.download_short")]
    DownloadShort { expected: u64, actual: u64 },
    #[error("storage.transfer.piece_rule")]
    PieceRule,
    #[error("storage.transfer.offset")]
    OffsetMismatch { expected: u64, actual: u64 },
    #[error("storage.transfer.incomplete")]
    UploadIncomplete { confirmed: u64, total: u64 },
    #[error("storage.transfer.cancelled")]
    Cancelled,
    #[error("storage.transfer.source")]
    SourceFailed,
    #[error("storage.transfer.sink")]
    SinkFailed,
    #[error("{0}")]
    Provider(#[from] provider_api::Error),
    #[error("{0}")]
    Crypto(#[from] crypto::Error),
    #[error("{0}")]
    Support(#[from] support::Error),
}

impl Error {
    #[must_use]
    pub fn code(&self) -> &str {
        match self {
            Self::InsufficientSpace { .. } => "storage.placement.insufficient_space",
            Self::PlacementOverflow => "storage.placement.overflow",
            Self::InvalidLayout => "storage.plan.invalid_layout",
            Self::InvalidTransition { .. } => "storage.journal.invalid_transition",
            Self::JournalMissing => "storage.journal.missing",
            Self::JournalStore => "storage.journal.store",
            Self::ReservationStore => "storage.reservation.store",
            Self::ReservationOverflow => "storage.reservation.overflow",
            Self::MissingProvider { .. } => "storage.provider.missing",
            Self::CommitFailed => "storage.commit.failed",
            Self::MissingKey => "storage.crypto.key_missing",
            Self::StoredSizeMismatch { .. } => "storage.crypto.stored_size",
            Self::ProviderSizeMismatch { .. } => "storage.verify.provider_size",
            Self::ChecksumMismatch => "storage.verify.checksum",
            Self::AppHashMismatch => "storage.verify.app_hash",
            Self::MetadataMismatch => "storage.verify.metadata",
            Self::DownloadShort { .. } => "storage.verify.download_short",
            Self::PieceRule => "storage.transfer.piece_rule",
            Self::OffsetMismatch { .. } => "storage.transfer.offset",
            Self::UploadIncomplete { .. } => "storage.transfer.incomplete",
            Self::Cancelled => "storage.transfer.cancelled",
            Self::SourceFailed => "storage.transfer.source",
            Self::SinkFailed => "storage.transfer.sink",
            Self::Provider(error) => error.code(),
            Self::Crypto(error) => error.code(),
            Self::Support(error) => error.code(),
        }
    }

    #[must_use]
    pub fn stable_kind(&self) -> ErrorKind {
        match self {
            Self::InsufficientSpace { .. } => ErrorKind::QuotaExceeded,
            Self::PlacementOverflow
            | Self::InvalidTransition { .. }
            | Self::JournalStore
            | Self::ReservationStore
            | Self::ReservationOverflow
            | Self::MissingProvider { .. }
            | Self::CommitFailed
            | Self::MissingKey
            | Self::StoredSizeMismatch { .. }
            | Self::PieceRule
            | Self::OffsetMismatch { .. }
            | Self::UploadIncomplete { .. } => ErrorKind::Bug,
            Self::InvalidLayout
            | Self::ProviderSizeMismatch { .. }
            | Self::ChecksumMismatch
            | Self::AppHashMismatch
            | Self::MetadataMismatch
            | Self::DownloadShort { .. } => ErrorKind::Integrity,
            Self::JournalMissing => ErrorKind::NotFound,
            Self::Cancelled => ErrorKind::UserActionRequired,
            Self::SourceFailed | Self::SinkFailed => ErrorKind::Transient,
            Self::Provider(error) => provider_api::error_kind_of(error),
            Self::Crypto(error) => error.stable_kind(),
            Self::Support(error) => error.stable_kind(),
        }
    }

    #[must_use]
    pub fn retry_after_ms(&self) -> Option<u64> {
        match self {
            Self::Provider(error) => provider_api::retry_after_ms(error),
            _ => None,
        }
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }
}

pub(crate) fn check_cancel(cancel: &CancelFlag) -> Result<(), Error> {
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    Ok(())
}

impl ErrorKindOf for Error {
    fn error_kind_of(&self) -> ErrorKind {
        self.stable_kind()
    }
}

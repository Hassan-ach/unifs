use unifs_support::ErrorKindOf;
use unifs_types::ErrorKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("crypto.integrity.magic")]
    Magic,
    #[error("crypto.integrity.format_version")]
    FormatVersion,
    #[error("crypto.integrity.truncated")]
    Truncated,
    #[error("crypto.integrity.kdf_id")]
    KdfId,
    #[error("crypto.integrity.kdf_bounds")]
    KdfBounds,
    #[error("crypto.integrity.body_too_large")]
    BodyTooLarge,
    #[error("crypto.integrity.aead")]
    Aead,
    #[error("crypto.integrity.cbor")]
    Cbor,
    #[error("crypto.integrity.envelope_shape")]
    EnvelopeShape,
    #[error("crypto.integrity.key_version")]
    KeyVersion,
    #[error("crypto.integrity.content_type")]
    ContentType,
    #[error("crypto.integrity.segment_size")]
    SegmentSize,
    #[error("crypto.integrity.segment_length")]
    SegmentLength,
    #[error("crypto.integrity.segment_order")]
    SegmentOrder,
    #[error("crypto.integrity.binding")]
    Binding,
    #[error("crypto.integrity.container_too_large")]
    ContainerTooLarge,
    #[error("crypto.integrity.compression")]
    Compression,
    #[error("crypto.integrity.compression_bound")]
    CompressionBound,
    #[error("crypto.integrity.compression_level")]
    CompressionLevel,
    #[error("crypto.recovery.invalid_length")]
    RecoveryInvalidLength,
    #[error("crypto.recovery.invalid_char")]
    RecoveryInvalidChar,
    #[error("crypto.recovery.checksum")]
    RecoveryChecksum,
    #[error("crypto.recovery.version")]
    RecoveryVersion,
    #[error("crypto.journal.invalid_transition")]
    JournalInvalidTransition,
    #[error("crypto.journal.recovery_set_shape")]
    JournalRecoverySetShape,
    #[error("crypto.internal.derivation")]
    Derivation,
    #[error("crypto.rng.entropy_unavailable")]
    EntropyUnavailable,
}

impl Error {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Magic => "crypto.integrity.magic",
            Self::FormatVersion => "crypto.integrity.format_version",
            Self::Truncated => "crypto.integrity.truncated",
            Self::KdfId => "crypto.integrity.kdf_id",
            Self::KdfBounds => "crypto.integrity.kdf_bounds",
            Self::BodyTooLarge => "crypto.integrity.body_too_large",
            Self::Aead => "crypto.integrity.aead",
            Self::Cbor => "crypto.integrity.cbor",
            Self::EnvelopeShape => "crypto.integrity.envelope_shape",
            Self::KeyVersion => "crypto.integrity.key_version",
            Self::ContentType => "crypto.integrity.content_type",
            Self::SegmentSize => "crypto.integrity.segment_size",
            Self::SegmentLength => "crypto.integrity.segment_length",
            Self::SegmentOrder => "crypto.integrity.segment_order",
            Self::Binding => "crypto.integrity.binding",
            Self::ContainerTooLarge => "crypto.integrity.container_too_large",
            Self::Compression => "crypto.integrity.compression",
            Self::CompressionBound => "crypto.integrity.compression_bound",
            Self::CompressionLevel => "crypto.integrity.compression_level",
            Self::RecoveryInvalidLength => "crypto.recovery.invalid_length",
            Self::RecoveryInvalidChar => "crypto.recovery.invalid_char",
            Self::RecoveryChecksum => "crypto.recovery.checksum",
            Self::RecoveryVersion => "crypto.recovery.version",
            Self::JournalInvalidTransition => "crypto.journal.invalid_transition",
            Self::JournalRecoverySetShape => "crypto.journal.recovery_set_shape",
            Self::Derivation => "crypto.internal.derivation",
            Self::EntropyUnavailable => "crypto.rng.entropy_unavailable",
        }
    }

    #[must_use]
    pub fn stable_kind(&self) -> ErrorKind {
        match self {
            Self::RecoveryInvalidLength
            | Self::RecoveryInvalidChar
            | Self::RecoveryChecksum
            | Self::RecoveryVersion => ErrorKind::UserActionRequired,
            Self::ContainerTooLarge
            | Self::CompressionLevel
            | Self::JournalInvalidTransition
            | Self::JournalRecoverySetShape
            | Self::Derivation
            | Self::EntropyUnavailable => ErrorKind::Bug,
            _ => ErrorKind::Integrity,
        }
    }
}

impl ErrorKindOf for Error {
    fn error_kind_of(&self) -> ErrorKind {
        self.stable_kind()
    }
}

impl From<unifs_support::Error> for Error {
    fn from(_: unifs_support::Error) -> Self {
        Self::EntropyUnavailable
    }
}

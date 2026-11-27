use unifs_support::ErrorKindOf;
use unifs_types::ErrorKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorDetail {
    OpenFailed,
    StorageFailed,
    SchemaUnsupported,
    SchemaMigration,
    Uninitialized,
    AlreadyInitialized,
    DeviceMismatch,
    MetaInvalid,
    Encode,
    Decode,
    JournalMissing,
    JournalExists,
    JournalNotPending,
    JournalKind,
    JournalPayload,
    RevisionRegression,
    InvalidOp,
    InvalidNode,
    AccountExists,
    AccountMissing,
    AccountInUse,
    NodeExists,
    NodeMissing,
    ParentMissing,
    ParentNotFolder,
    RootExists,
    RootNotFolder,
    RootDelete,
    RootMove,
    Cycle,
    NotAFile,
    PartsShape,
    MasterExists,
    ConfigUnsupported,
    RotationOpen,
    RotationMissing,
    Constraint,
    ValueRange,
    RecordSequence,
    SnapshotInvalid,
    ThumbnailTooLarge,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{code}")]
pub struct Error {
    code: &'static str,
    kind: ErrorKind,
    detail: ErrorDetail,
}

impl Error {
    #[must_use]
    pub fn code(&self) -> &'static str {
        self.code
    }

    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    #[must_use]
    pub fn detail(&self) -> ErrorDetail {
        self.detail
    }

    const fn new(code: &'static str, kind: ErrorKind, detail: ErrorDetail) -> Self {
        Self { code, kind, detail }
    }

    pub(crate) const fn open_failed() -> Self {
        Self::new("db.open.failed", ErrorKind::Transient, ErrorDetail::OpenFailed)
    }

    pub(crate) const fn storage_failed() -> Self {
        Self::new("db.storage.failed", ErrorKind::Transient, ErrorDetail::StorageFailed)
    }

    pub(crate) const fn schema_unsupported() -> Self {
        Self::new("db.schema.unsupported", ErrorKind::Integrity, ErrorDetail::SchemaUnsupported)
    }

    pub(crate) const fn schema_migration() -> Self {
        Self::new("db.schema.migration", ErrorKind::Bug, ErrorDetail::SchemaMigration)
    }

    pub(crate) const fn uninitialized() -> Self {
        Self::new("db.meta.uninitialized", ErrorKind::Integrity, ErrorDetail::Uninitialized)
    }

    pub(crate) const fn already_initialized() -> Self {
        Self::new(
            "db.meta.already_initialized",
            ErrorKind::Conflict,
            ErrorDetail::AlreadyInitialized,
        )
    }

    pub(crate) const fn device_mismatch() -> Self {
        Self::new("db.meta.device_mismatch", ErrorKind::Conflict, ErrorDetail::DeviceMismatch)
    }

    pub(crate) const fn meta_invalid() -> Self {
        Self::new("db.meta.invalid_value", ErrorKind::Integrity, ErrorDetail::MetaInvalid)
    }

    pub(crate) const fn encode() -> Self {
        Self::new("db.serialization.encode", ErrorKind::Bug, ErrorDetail::Encode)
    }

    pub(crate) const fn decode() -> Self {
        Self::new("db.serialization.decode", ErrorKind::Integrity, ErrorDetail::Decode)
    }

    pub(crate) const fn journal_missing() -> Self {
        Self::new("db.journal.entry_missing", ErrorKind::Integrity, ErrorDetail::JournalMissing)
    }

    pub(crate) const fn journal_exists() -> Self {
        Self::new("db.journal.entry_exists", ErrorKind::Conflict, ErrorDetail::JournalExists)
    }

    pub(crate) const fn journal_not_pending() -> Self {
        Self::new(
            "db.journal.entry_not_pending",
            ErrorKind::Conflict,
            ErrorDetail::JournalNotPending,
        )
    }

    pub(crate) const fn journal_kind() -> Self {
        Self::new("db.journal.kind_mismatch", ErrorKind::Integrity, ErrorDetail::JournalKind)
    }

    pub(crate) const fn journal_payload() -> Self {
        Self::new("db.journal.payload_mismatch", ErrorKind::Integrity, ErrorDetail::JournalPayload)
    }

    pub(crate) const fn revision_regression() -> Self {
        Self::new(
            "db.journal.revision_regression",
            ErrorKind::Conflict,
            ErrorDetail::RevisionRegression,
        )
    }

    pub(crate) const fn invalid_op() -> Self {
        Self::new("db.projection.invalid_op", ErrorKind::Integrity, ErrorDetail::InvalidOp)
    }

    pub(crate) const fn invalid_node() -> Self {
        Self::new("db.projection.invalid_node", ErrorKind::Integrity, ErrorDetail::InvalidNode)
    }

    pub(crate) const fn account_exists() -> Self {
        Self::new("db.projection.account_exists", ErrorKind::Conflict, ErrorDetail::AccountExists)
    }

    pub(crate) const fn account_missing() -> Self {
        Self::new(
            "db.projection.account_missing",
            ErrorKind::Integrity,
            ErrorDetail::AccountMissing,
        )
    }

    pub(crate) const fn account_in_use() -> Self {
        Self::new("db.projection.account_in_use", ErrorKind::Conflict, ErrorDetail::AccountInUse)
    }

    pub(crate) const fn node_exists() -> Self {
        Self::new("db.projection.node_exists", ErrorKind::Conflict, ErrorDetail::NodeExists)
    }

    pub(crate) const fn node_missing() -> Self {
        Self::new("db.projection.node_missing", ErrorKind::Integrity, ErrorDetail::NodeMissing)
    }

    pub(crate) const fn parent_missing() -> Self {
        Self::new("db.projection.parent_missing", ErrorKind::Integrity, ErrorDetail::ParentMissing)
    }

    pub(crate) const fn parent_not_folder() -> Self {
        Self::new(
            "db.projection.parent_not_folder",
            ErrorKind::Integrity,
            ErrorDetail::ParentNotFolder,
        )
    }

    pub(crate) const fn root_exists() -> Self {
        Self::new("db.projection.root_exists", ErrorKind::Conflict, ErrorDetail::RootExists)
    }

    pub(crate) const fn root_not_folder() -> Self {
        Self::new("db.projection.root_not_folder", ErrorKind::Integrity, ErrorDetail::RootNotFolder)
    }

    pub(crate) const fn root_delete() -> Self {
        Self::new("db.projection.root_delete", ErrorKind::Integrity, ErrorDetail::RootDelete)
    }

    pub(crate) const fn root_move() -> Self {
        Self::new("db.projection.root_move", ErrorKind::Integrity, ErrorDetail::RootMove)
    }

    pub(crate) const fn cycle() -> Self {
        Self::new("db.projection.cycle", ErrorKind::Integrity, ErrorDetail::Cycle)
    }

    pub(crate) const fn not_a_file() -> Self {
        Self::new("db.projection.not_a_file", ErrorKind::Integrity, ErrorDetail::NotAFile)
    }

    pub(crate) const fn parts_shape() -> Self {
        Self::new("db.projection.parts_shape", ErrorKind::Integrity, ErrorDetail::PartsShape)
    }

    pub(crate) const fn master_exists() -> Self {
        Self::new("db.projection.master_exists", ErrorKind::Conflict, ErrorDetail::MasterExists)
    }

    pub(crate) const fn config_unsupported() -> Self {
        Self::new(
            "db.projection.config_unsupported",
            ErrorKind::Integrity,
            ErrorDetail::ConfigUnsupported,
        )
    }

    pub(crate) const fn rotation_open() -> Self {
        Self::new("db.projection.rotation_open", ErrorKind::Conflict, ErrorDetail::RotationOpen)
    }

    pub(crate) const fn rotation_missing() -> Self {
        Self::new(
            "db.projection.rotation_missing",
            ErrorKind::Conflict,
            ErrorDetail::RotationMissing,
        )
    }

    pub(crate) const fn constraint() -> Self {
        Self::new("db.projection.constraint", ErrorKind::Integrity, ErrorDetail::Constraint)
    }

    pub(crate) const fn value_range() -> Self {
        Self::new("db.projection.value_range", ErrorKind::Integrity, ErrorDetail::ValueRange)
    }

    pub(crate) const fn record_sequence() -> Self {
        Self::new("db.rebuild.record_sequence", ErrorKind::Integrity, ErrorDetail::RecordSequence)
    }

    #[allow(dead_code)]
    pub(crate) const fn snapshot_invalid() -> Self {
        Self::new("db.rebuild.snapshot_invalid", ErrorKind::Integrity, ErrorDetail::SnapshotInvalid)
    }

    pub(crate) const fn thumbnail_too_large() -> Self {
        Self::new("db.thumbnail.too_large", ErrorKind::Integrity, ErrorDetail::ThumbnailTooLarge)
    }
}

impl From<rusqlite::Error> for Error {
    fn from(value: rusqlite::Error) -> Self {
        match &value {
            rusqlite::Error::SqliteFailure(code, _)
                if code.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Self::constraint()
            }
            _ => Self::storage_failed(),
        }
    }
}

impl ErrorKindOf for Error {
    fn error_kind_of(&self) -> ErrorKind {
        self.kind
    }
}

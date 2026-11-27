use unifs_types::ErrorKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorDetail {
    Unavailable,
    PayloadTooLarge,
    EntryCorrupt,
    OperationFailed,
    InternalLock,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{code}")]
pub struct Error {
    code: &'static str,
    kind: ErrorKind,
    detail: ErrorDetail,
    actual: Option<u64>,
    maximum: Option<u64>,
}

impl Error {
    #[must_use]
    pub fn unavailable() -> Self {
        Self::new("credstore.unavailable", ErrorKind::UserActionRequired, ErrorDetail::Unavailable)
    }

    #[must_use]
    pub fn payload_too_large(actual: u64, maximum: u64) -> Self {
        Self {
            code: "credstore.payload.too_large",
            kind: ErrorKind::Bug,
            detail: ErrorDetail::PayloadTooLarge,
            actual: Some(actual),
            maximum: Some(maximum),
        }
    }

    #[must_use]
    pub fn entry_corrupt() -> Self {
        Self::new("credstore.entry.corrupt", ErrorKind::Integrity, ErrorDetail::EntryCorrupt)
    }

    #[must_use]
    pub fn operation_failed() -> Self {
        Self::new("credstore.operation.failed", ErrorKind::Transient, ErrorDetail::OperationFailed)
    }

    #[must_use]
    pub fn internal_lock() -> Self {
        Self::new("credstore.internal.lock", ErrorKind::Bug, ErrorDetail::InternalLock)
    }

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

    #[must_use]
    pub fn actual(&self) -> Option<u64> {
        self.actual
    }

    #[must_use]
    pub fn maximum(&self) -> Option<u64> {
        self.maximum
    }

    fn new(code: &'static str, kind: ErrorKind, detail: ErrorDetail) -> Self {
        Self { code, kind, detail, actual: None, maximum: None }
    }
}

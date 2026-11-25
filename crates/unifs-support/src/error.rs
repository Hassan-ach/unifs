//! Support crate errors (specs/unifs-support.md §7).

use unifs_types::ErrorKind;

/// Configuration or port failure inside `unifs-support`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}")]
pub struct Error {
    code: &'static str,
    detail: ErrorDetail,
    context: Option<ErrorContext>,
}

/// Static detail token for a support error (no free-form text).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorDetail {
    InvalidType,
    OutOfRange,
    RelationViolation,
    Parse,
    InvalidTimestamp,
    EntropyUnavailable,
}

/// Safe structured context: key path and optional numeric bounds only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorContext {
    key_path: &'static str,
    bound_lo: Option<u64>,
    bound_hi: Option<u64>,
}

impl ErrorContext {
    #[must_use]
    pub fn key_path(&self) -> &'static str {
        self.key_path
    }

    #[must_use]
    pub fn bound_lo(&self) -> Option<u64> {
        self.bound_lo
    }

    #[must_use]
    pub fn bound_hi(&self) -> Option<u64> {
        self.bound_hi
    }
}

impl Error {
    #[must_use]
    pub fn code(&self) -> &'static str {
        self.code
    }

    #[must_use]
    pub fn detail(&self) -> ErrorDetail {
        self.detail
    }

    #[must_use]
    pub fn context(&self) -> Option<&ErrorContext> {
        self.context.as_ref()
    }

    #[must_use]
    pub fn stable_kind(&self) -> ErrorKind {
        match self.detail {
            ErrorDetail::InvalidType
            | ErrorDetail::OutOfRange
            | ErrorDetail::RelationViolation
            | ErrorDetail::Parse => ErrorKind::UserActionRequired,
            ErrorDetail::InvalidTimestamp | ErrorDetail::EntropyUnavailable => ErrorKind::Bug,
        }
    }

    #[must_use]
    pub fn invalid_type(key_path: &'static str) -> Self {
        Self {
            code: "support.config.invalid_type",
            detail: ErrorDetail::InvalidType,
            context: Some(ErrorContext { key_path, bound_lo: None, bound_hi: None }),
        }
    }

    #[must_use]
    pub fn out_of_range(key_path: &'static str, bound_lo: u64, bound_hi: u64) -> Self {
        Self {
            code: "support.config.out_of_range",
            detail: ErrorDetail::OutOfRange,
            context: Some(ErrorContext {
                key_path,
                bound_lo: Some(bound_lo),
                bound_hi: Some(bound_hi),
            }),
        }
    }

    #[must_use]
    pub fn relation_violation() -> Self {
        Self {
            code: "support.config.relation_violation",
            detail: ErrorDetail::RelationViolation,
            context: None,
        }
    }

    #[must_use]
    pub fn parse() -> Self {
        Self { code: "support.config.parse", detail: ErrorDetail::Parse, context: None }
    }

    #[must_use]
    pub fn invalid_timestamp() -> Self {
        Self {
            code: "support.clock.invalid_timestamp",
            detail: ErrorDetail::InvalidTimestamp,
            context: None,
        }
    }

    #[must_use]
    pub fn entropy_unavailable() -> Self {
        Self {
            code: "support.rng.entropy_unavailable",
            detail: ErrorDetail::EntropyUnavailable,
            context: None,
        }
    }
}

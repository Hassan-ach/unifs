//! Stable error kinds and crate-local errors (specs/unifs-types.md §7).

use std::borrow::Cow;

/// Cross-cutting error kinds (technical-spec.md §4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum ErrorKind {
    Transient,
    RateLimited,
    AuthExpired,
    QuotaExceeded,
    NotFound,
    Integrity,
    Conflict,
    UserActionRequired,
    Bug,
}

/// Which validator or parser failed (no free-form user text).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorDetail {
    ParseUuidInvalidFormat,
    ParseLookupIdInvalidLength,
    ParseLookupIdInvalidHex,
    ParseBindingIdInvalidLength,
    ParseBindingIdInvalidHex,
    ParseCloudObjectNameInvalidLength,
    ParseCloudObjectNameInvalidHex,
    ParseProviderObjectIdTooLong,
    ParseProviderObjectIdInvalidUtf8,
    ValidateField,
    InternalInvalidEnum,
    InternalEncoder,
}

/// Crate error with stable bus code (specs/unifs-types.md §7.3).
#[derive(Debug, Clone, thiserror::Error)]
#[error("{code}")]
pub struct Error {
    pub code: Cow<'static, str>,
    pub kind: ErrorKind,
    pub detail: ErrorDetail,
    pub field: Option<&'static str>,
}

impl Error {
    /// Stable bus code. Validate failures use `types.validate.<record>.<field>`.
    #[must_use]
    pub fn error_kind(&self) -> ErrorKind {
        self.kind
    }

    /// Stable code string for the bus envelope.
    #[must_use]
    pub fn error_code(&self) -> &str {
        &self.code
    }

    pub(crate) fn parse_uuid_invalid() -> Self {
        Self::borrowed(
            "types.parse.uuid.invalid_format",
            ErrorKind::Integrity,
            ErrorDetail::ParseUuidInvalidFormat,
            None,
        )
    }

    pub(crate) fn parse_hex(field: &'static str, code: &'static str, detail: ErrorDetail) -> Self {
        Self::borrowed(code, ErrorKind::Integrity, detail, Some(field))
    }

    /// Shape failure. `code` is `types.validate.<record>.<field>` (spec §7.3).
    pub(crate) fn validate(record: &'static str, field: &'static str) -> Self {
        Self {
            code: Cow::Owned(format!("types.validate.{record}.{field}")),
            kind: ErrorKind::Integrity,
            detail: ErrorDetail::ValidateField,
            field: Some(field),
        }
    }

    /// Unknown enum wire value (spec §7.3 `types.internal.invalid_enum`).
    pub(crate) fn internal_invalid_enum() -> Self {
        Self::borrowed(
            "types.internal.invalid_enum",
            ErrorKind::Bug,
            ErrorDetail::InternalInvalidEnum,
            None,
        )
    }

    fn borrowed(
        code: &'static str,
        kind: ErrorKind,
        detail: ErrorDetail,
        field: Option<&'static str>,
    ) -> Self {
        Self { code: Cow::Borrowed(code), kind, detail, field }
    }
}

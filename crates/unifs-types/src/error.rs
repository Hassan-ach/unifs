//! Stable error kinds and crate-local errors (specs/unifs-types.md §7).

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
    pub code: &'static str,
    pub kind: ErrorKind,
    pub detail: ErrorDetail,
    pub field: Option<&'static str>,
}

impl Error {
    pub fn error_kind(&self) -> ErrorKind {
        self.kind
    }

    pub fn error_code(&self) -> &'static str {
        self.code
    }

    pub(crate) fn parse_uuid_invalid() -> Self {
        Self {
            code: "types.parse.uuid.invalid_format",
            kind: ErrorKind::Integrity,
            detail: ErrorDetail::ParseUuidInvalidFormat,
            field: None,
        }
    }

    pub(crate) fn parse_hex(field: &'static str, code: &'static str, detail: ErrorDetail) -> Self {
        Self { code, kind: ErrorKind::Integrity, detail, field: Some(field) }
    }

    pub(crate) fn validate(record: &'static str, field: &'static str) -> Self {
        Self {
            code: match record {
                "account" => "types.validate.account",
                "node" => "types.validate.node",
                "part" => "types.validate.part",
                "snapshot" => "types.validate.snapshot",
                "change_record" => "types.validate.change_record",
                "storage_config" => "types.validate.storage_config",
                "vault_op" => "types.validate.vault_op",
                "pending" => "types.validate.pending",
                _ => "types.validate.field",
            },
            kind: ErrorKind::Integrity,
            detail: ErrorDetail::ValidateField,
            field: Some(field),
        }
    }

    #[allow(dead_code)]
    pub(crate) fn internal_invalid_enum() -> Self {
        Self {
            code: "types.internal.invalid_enum",
            kind: ErrorKind::Bug,
            detail: ErrorDetail::InternalInvalidEnum,
            field: None,
        }
    }
}

use std::borrow::Cow;

use unifs_support::ErrorKindOf;
use unifs_types::ErrorKind;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}")]
pub struct Error {
    code: Cow<'static, str>,
    kind: ErrorKind,
}

impl Error {
    #[must_use]
    pub fn code(&self) -> &str {
        &self.code
    }

    #[must_use]
    pub fn stable_kind(&self) -> ErrorKind {
        self.kind
    }

    pub(crate) fn name_unknown() -> Self {
        Self::integrity("vault.name.unknown")
    }

    pub(crate) fn name_revision() -> Self {
        Self::integrity("vault.name.revision")
    }

    pub(crate) fn name_suffix() -> Self {
        Self::integrity("vault.name.suffix")
    }

    pub(crate) fn name_recovery_copy() -> Self {
        Self::integrity("vault.name.recovery_copy")
    }

    pub(crate) fn rng_entropy() -> Self {
        Self::bug("vault.rng.entropy_unavailable")
    }

    pub(crate) fn integrity(code: &'static str) -> Self {
        Self { code: Cow::Borrowed(code), kind: ErrorKind::Integrity }
    }

    pub(crate) fn bug(code: &'static str) -> Self {
        Self { code: Cow::Borrowed(code), kind: ErrorKind::Bug }
    }
}

impl ErrorKindOf for Error {
    fn error_kind_of(&self) -> ErrorKind {
        self.kind
    }
}

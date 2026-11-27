use std::borrow::Cow;

use unifs_support::ErrorKindOf;
use unifs_types::ErrorKind;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}")]
pub struct Error {
    code: Cow<'static, str>,
    kind: ErrorKind,
}

const CATALOG: &[(&str, ErrorKind)] = &[
    ("sync.name.change", ErrorKind::Integrity),
    ("sync.name.envelope", ErrorKind::Integrity),
    ("sync.revision.missing", ErrorKind::Integrity),
    ("sync.revision.overflow", ErrorKind::Integrity),
    ("sync.envelope.missing", ErrorKind::Integrity),
    ("sync.envelope.overflow", ErrorKind::Integrity),
    ("sync.commit.empty", ErrorKind::Bug),
    ("sync.rebase.name_too_long", ErrorKind::Integrity),
    ("sync.rebase.suffix_exhausted", ErrorKind::Bug),
    ("sync.poll.inconsistent", ErrorKind::Integrity),
    ("sync.poll.out_of_order", ErrorKind::Conflict),
    ("sync.rotation.local_pending", ErrorKind::Conflict),
    ("sync.rotation.other_device_pending", ErrorKind::Conflict),
    ("sync.projection.apply", ErrorKind::Transient),
    ("sync.projection.rebuild", ErrorKind::Transient),
];

impl Error {
    #[must_use]
    pub fn catalog() -> &'static [(&'static str, ErrorKind)] {
        CATALOG
    }

    #[must_use]
    pub fn code(&self) -> &str {
        &self.code
    }

    #[must_use]
    pub fn stable_kind(&self) -> ErrorKind {
        self.kind
    }

    pub(crate) fn name_change() -> Self {
        Self::integrity("sync.name.change")
    }

    pub(crate) fn name_envelope() -> Self {
        Self::integrity("sync.name.envelope")
    }

    pub(crate) fn revision_missing() -> Self {
        Self::integrity("sync.revision.missing")
    }

    pub(crate) fn revision_overflow() -> Self {
        Self::integrity("sync.revision.overflow")
    }

    pub(crate) fn commit_empty() -> Self {
        Self::bug("sync.commit.empty")
    }

    #[must_use]
    pub fn projection_apply() -> Self {
        Self::transient("sync.projection.apply")
    }

    #[must_use]
    pub fn projection_rebuild() -> Self {
        Self::transient("sync.projection.rebuild")
    }

    pub(crate) fn envelope_missing() -> Self {
        Self::integrity("sync.envelope.missing")
    }

    pub(crate) fn envelope_overflow() -> Self {
        Self::integrity("sync.envelope.overflow")
    }

    pub(crate) fn is_name_too_long(&self) -> bool {
        self.code == "sync.rebase.name_too_long"
    }

    pub(crate) fn name_too_long() -> Self {
        Self::integrity("sync.rebase.name_too_long")
    }

    pub(crate) fn suffix_exhausted() -> Self {
        Self::bug("sync.rebase.suffix_exhausted")
    }

    pub(crate) fn poll_inconsistent() -> Self {
        Self::integrity("sync.poll.inconsistent")
    }

    pub(crate) fn poll_out_of_order() -> Self {
        Self::conflict("sync.poll.out_of_order")
    }

    pub(crate) fn rotation_local_pending() -> Self {
        Self::conflict("sync.rotation.local_pending")
    }

    pub(crate) fn rotation_other_device_pending() -> Self {
        Self::conflict("sync.rotation.other_device_pending")
    }

    fn integrity(code: &'static str) -> Self {
        Self { code: Cow::Borrowed(code), kind: ErrorKind::Integrity }
    }

    fn conflict(code: &'static str) -> Self {
        Self { code: Cow::Borrowed(code), kind: ErrorKind::Conflict }
    }

    fn bug(code: &'static str) -> Self {
        Self { code: Cow::Borrowed(code), kind: ErrorKind::Bug }
    }

    fn transient(code: &'static str) -> Self {
        Self { code: Cow::Borrowed(code), kind: ErrorKind::Transient }
    }
}

impl ErrorKindOf for Error {
    fn error_kind_of(&self) -> ErrorKind {
        self.kind
    }
}

impl From<unifs_vault::Error> for Error {
    fn from(error: unifs_vault::Error) -> Self {
        Self { code: Cow::Owned(error.code().to_owned()), kind: error.stable_kind() }
    }
}

impl From<unifs_types::Error> for Error {
    fn from(error: unifs_types::Error) -> Self {
        Self { code: Cow::Owned(error.error_code().to_owned()), kind: error.error_kind() }
    }
}

impl From<unifs_support::Error> for Error {
    fn from(error: unifs_support::Error) -> Self {
        Self { code: Cow::Borrowed(error.code()), kind: error.stable_kind() }
    }
}

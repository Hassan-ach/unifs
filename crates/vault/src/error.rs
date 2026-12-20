use std::borrow::Cow;

use support::ErrorKindOf;
use types::ErrorKind;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}")]
pub struct Error {
    code: Cow<'static, str>,
    kind: ErrorKind,
}

const CATALOG: &[(&str, ErrorKind)] = &[
    ("vault.name.unknown", ErrorKind::Integrity),
    ("vault.name.revision", ErrorKind::Integrity),
    ("vault.name.suffix", ErrorKind::Integrity),
    ("vault.rng.entropy_unavailable", ErrorKind::Bug),
    ("vault.integrity.content_type", ErrorKind::Integrity),
    ("vault.integrity.key_version", ErrorKind::Integrity),
    ("vault.integrity.vault_id", ErrorKind::Integrity),
    ("vault.integrity.revision", ErrorKind::Integrity),
    ("vault.integrity.cbor", ErrorKind::Integrity),
    ("vault.integrity.cbor_structure", ErrorKind::Integrity),
    ("vault.integrity.cbor_depth", ErrorKind::Integrity),
    ("vault.integrity.cbor_limit", ErrorKind::Integrity),
    ("vault.integrity.trailing", ErrorKind::Integrity),
    ("vault.encode.revision", ErrorKind::Bug),
    ("vault.decode.limit", ErrorKind::Bug),
    ("vault.revision.base_mismatch", ErrorKind::Conflict),
    ("vault.revision.out_of_order", ErrorKind::Conflict),
    ("vault.revision.overflow", ErrorKind::Integrity),
    ("vault.replay.account_exists", ErrorKind::Integrity),
    ("vault.replay.account_missing", ErrorKind::Integrity),
    ("vault.replay.account_in_use", ErrorKind::Integrity),
    ("vault.replay.node_exists", ErrorKind::Integrity),
    ("vault.replay.node_missing", ErrorKind::Integrity),
    ("vault.replay.node_identity", ErrorKind::Integrity),
    ("vault.replay.name_exists", ErrorKind::Integrity),
    ("vault.replay.parent_missing", ErrorKind::Integrity),
    ("vault.replay.parent_not_folder", ErrorKind::Integrity),
    ("vault.replay.root", ErrorKind::Integrity),
    ("vault.replay.cycle", ErrorKind::Integrity),
    ("vault.replay.folder_not_empty", ErrorKind::Integrity),
    ("vault.replay.not_a_file", ErrorKind::Integrity),
    ("vault.replay.part_file", ErrorKind::Integrity),
    ("vault.replay.part_index", ErrorKind::Integrity),
    ("vault.replay.format_downgrade", ErrorKind::Integrity),
    ("vault.replay.pending_missing", ErrorKind::Integrity),
    ("vault.replay.rotation_open", ErrorKind::Integrity),
    ("vault.replay.rotation_not_open", ErrorKind::Integrity),
    ("vault.replay.rotation_pending", ErrorKind::Integrity),
    ("vault.replay.invariant", ErrorKind::Integrity),
    ("vault.compaction.policy", ErrorKind::Bug),
    ("vault.compaction.stale", ErrorKind::Integrity),
    ("vault.compaction.gap", ErrorKind::Conflict),
    ("vault.pending.rotation_blocked", ErrorKind::Conflict),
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

    pub(crate) fn name_unknown() -> Self {
        Self::integrity("vault.name.unknown")
    }

    pub(crate) fn name_revision() -> Self {
        Self::integrity("vault.name.revision")
    }

    pub(crate) fn name_suffix() -> Self {
        Self::integrity("vault.name.suffix")
    }

    pub(crate) fn rng_entropy() -> Self {
        Self::bug("vault.rng.entropy_unavailable")
    }

    pub(crate) fn cbor() -> Self {
        Self::integrity("vault.integrity.cbor")
    }

    pub(crate) fn cbor_structure() -> Self {
        Self::integrity("vault.integrity.cbor_structure")
    }

    pub(crate) fn cbor_depth() -> Self {
        Self::integrity("vault.integrity.cbor_depth")
    }

    pub(crate) fn cbor_limit() -> Self {
        Self::integrity("vault.integrity.cbor_limit")
    }

    pub(crate) fn trailing() -> Self {
        Self::integrity("vault.integrity.trailing")
    }

    pub(crate) fn content_type() -> Self {
        Self::integrity("vault.integrity.content_type")
    }

    pub(crate) fn key_version() -> Self {
        Self::integrity("vault.integrity.key_version")
    }

    pub(crate) fn vault_id() -> Self {
        Self::integrity("vault.integrity.vault_id")
    }

    pub(crate) fn revision() -> Self {
        Self::integrity("vault.integrity.revision")
    }

    pub(crate) fn encode_revision() -> Self {
        Self::bug("vault.encode.revision")
    }

    pub(crate) fn decode_limit() -> Self {
        Self::bug("vault.decode.limit")
    }

    pub(crate) fn parent_missing() -> Self {
        Self::integrity("vault.replay.parent_missing")
    }

    pub(crate) fn parent_not_folder() -> Self {
        Self::integrity("vault.replay.parent_not_folder")
    }

    pub(crate) fn cycle() -> Self {
        Self::integrity("vault.replay.cycle")
    }

    pub(crate) fn not_a_file() -> Self {
        Self::integrity("vault.replay.not_a_file")
    }

    pub(crate) fn part_index() -> Self {
        Self::integrity("vault.replay.part_index")
    }

    pub(crate) fn account_missing() -> Self {
        Self::integrity("vault.replay.account_missing")
    }

    pub(crate) fn invariant() -> Self {
        Self::integrity("vault.replay.invariant")
    }

    pub(crate) fn account_exists() -> Self {
        Self::integrity("vault.replay.account_exists")
    }

    pub(crate) fn account_in_use() -> Self {
        Self::integrity("vault.replay.account_in_use")
    }

    pub(crate) fn base_mismatch() -> Self {
        Self::conflict("vault.revision.base_mismatch")
    }

    pub(crate) fn out_of_order() -> Self {
        Self::conflict("vault.revision.out_of_order")
    }

    pub(crate) fn revision_overflow() -> Self {
        Self::integrity("vault.revision.overflow")
    }

    pub(crate) fn rotation_pending() -> Self {
        Self::integrity("vault.replay.rotation_pending")
    }

    pub(crate) fn node_exists() -> Self {
        Self::integrity("vault.replay.node_exists")
    }

    pub(crate) fn node_missing() -> Self {
        Self::integrity("vault.replay.node_missing")
    }

    pub(crate) fn node_identity() -> Self {
        Self::integrity("vault.replay.node_identity")
    }

    pub(crate) fn name_exists() -> Self {
        Self::integrity("vault.replay.name_exists")
    }

    pub(crate) fn root() -> Self {
        Self::integrity("vault.replay.root")
    }

    pub(crate) fn folder_not_empty() -> Self {
        Self::integrity("vault.replay.folder_not_empty")
    }

    pub(crate) fn part_file() -> Self {
        Self::integrity("vault.replay.part_file")
    }

    pub(crate) fn format_downgrade() -> Self {
        Self::integrity("vault.replay.format_downgrade")
    }

    pub(crate) fn pending_missing() -> Self {
        Self::integrity("vault.replay.pending_missing")
    }

    pub(crate) fn rotation_open() -> Self {
        Self::integrity("vault.replay.rotation_open")
    }

    pub(crate) fn rotation_not_open() -> Self {
        Self::integrity("vault.replay.rotation_not_open")
    }

    pub(crate) fn compaction_policy() -> Self {
        Self::bug("vault.compaction.policy")
    }

    pub(crate) fn compaction_stale() -> Self {
        Self::integrity("vault.compaction.stale")
    }

    pub(crate) fn compaction_gap() -> Self {
        Self::conflict("vault.compaction.gap")
    }

    pub(crate) fn rotation_blocked() -> Self {
        Self::conflict("vault.pending.rotation_blocked")
    }

    pub(crate) fn conflict(code: &'static str) -> Self {
        Self { code: Cow::Borrowed(code), kind: ErrorKind::Conflict }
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

impl From<crypto::Error> for Error {
    fn from(error: crypto::Error) -> Self {
        Self { code: Cow::Borrowed(error.code()), kind: error.stable_kind() }
    }
}

impl From<types::Error> for Error {
    fn from(error: types::Error) -> Self {
        Self { code: Cow::Owned(error.error_code().to_owned()), kind: error.error_kind() }
    }
}

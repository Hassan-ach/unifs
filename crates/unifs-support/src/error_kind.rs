//! Stable error-kind trait for `types::Error` (specs/unifs-support.md §4.3).

use unifs_types::{Error, ErrorKind};

/// Maps a `types::Error` to its stable cross-crate kind (never inspects display text).
pub trait ErrorKindOf {
    fn error_kind_of(&self) -> ErrorKind;
}

impl ErrorKindOf for Error {
    fn error_kind_of(&self) -> ErrorKind {
        self.error_kind()
    }
}

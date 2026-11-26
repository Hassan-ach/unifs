//! This crate's errors (specs/unifs-testkit.md §7.1, §7.2). Contract mismatches
//! are report rows, not errors; reports are returned on success.

/// One error value per testkit failure (spec §7.1).
#[derive(Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// A provider future was not ready on the first, single poll.
    #[error("testkit.contract.pending pending")]
    Pending,
}

impl Error {
    /// Stable bus code (spec §7.1).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Error::Pending => "testkit.contract.pending",
        }
    }

    /// Static detail token (spec §7.1).
    #[must_use]
    pub fn detail(&self) -> &'static str {
        match self {
            Error::Pending => "pending",
        }
    }
}

impl std::fmt::Debug for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The stable code and the detail token only (spec §7.1).
        write!(f, "{} {}", self.code(), self.detail())
    }
}

/// Maps every code in spec §7.1 to its stable kind (spec §7.2).
#[must_use]
pub fn kind_of(_error: &Error) -> unifs_types::ErrorKind {
    unifs_types::ErrorKind::Bug
}

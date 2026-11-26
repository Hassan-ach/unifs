//! This crate's errors (specs/unifs-testkit.md §7.1, §7.2). Contract mismatches
//! are report rows, not errors; reports are returned on success.

/// One error value per testkit failure (spec §7.1).
#[derive(Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// A provider future was not ready on the first, single poll.
    #[error("testkit.contract.pending pending")]
    Pending,
    /// A rejected prefix. The context is only the detail token (spec §7.1).
    #[error("testkit.input.invalid prefix")]
    InputPrefix,
    /// A rejected page cap. The context carries the rejected number (spec §7.1).
    #[error("testkit.input.invalid page_cap {page_cap}")]
    InputPageCap {
        /// The rejected page cap.
        page_cap: u64,
    },
}

impl Error {
    /// Stable bus code (spec §7.1).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Error::Pending => "testkit.contract.pending",
            Error::InputPrefix | Error::InputPageCap { .. } => "testkit.input.invalid",
        }
    }

    /// Static detail token (spec §7.1).
    #[must_use]
    pub fn detail(&self) -> &'static str {
        match self {
            Error::Pending => "pending",
            Error::InputPrefix => "prefix",
            Error::InputPageCap { .. } => "page_cap",
        }
    }
}

impl std::fmt::Debug for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The stable code, the detail token, and the numeric context only (spec §7.1).
        match self {
            Error::InputPageCap { page_cap } => {
                write!(f, "{} {} {page_cap}", self.code(), self.detail())
            }
            other => write!(f, "{} {}", other.code(), other.detail()),
        }
    }
}

/// Maps every code in spec §7.1 to its stable kind (spec §7.2).
#[must_use]
pub fn kind_of(_error: &Error) -> unifs_types::ErrorKind {
    unifs_types::ErrorKind::Bug
}

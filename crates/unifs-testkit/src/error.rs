#[derive(Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("testkit.contract.pending pending")]
    Pending,

    #[error("testkit.input.invalid prefix")]
    InputPrefix,

    #[error("testkit.input.invalid page_cap {page_cap}")]
    InputPageCap { page_cap: u64 },
}

impl Error {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Error::Pending => "testkit.contract.pending",
            Error::InputPrefix | Error::InputPageCap { .. } => "testkit.input.invalid",
        }
    }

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
        match self {
            Error::InputPageCap { page_cap } => {
                write!(f, "{} {} {page_cap}", self.code(), self.detail())
            }
            other => write!(f, "{} {}", other.code(), other.detail()),
        }
    }
}

#[must_use]
pub fn kind_of(_error: &Error) -> unifs_types::ErrorKind {
    unifs_types::ErrorKind::Bug
}

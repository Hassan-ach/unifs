use std::fmt;

use unifs_support::ErrorKindOf;
use unifs_types::ErrorKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorDetail {
    Length,
    Alphabet,
    RedirectPath,
    Bind,
    Accept,
    Runtime,
    Timeout,
    Cancelled,
    Browser,
    Denied,
    State,
    Malformed,
}

impl ErrorDetail {
    const fn token(self) -> &'static str {
        match self {
            Self::Length => "length",
            Self::Alphabet => "alphabet",
            Self::RedirectPath => "redirect_path",
            Self::Bind => "bind",
            Self::Accept => "accept",
            Self::Runtime => "runtime",
            Self::Timeout => "timeout",
            Self::Cancelled => "cancelled",
            Self::Browser => "browser",
            Self::Denied => "denied",
            Self::State => "state",
            Self::Malformed => "malformed",
        }
    }
}

pub const REDIRECT_PATH_MAX: u64 = crate::limits::REDIRECT_PATH_MAX_BYTES as u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ErrorContext {
    code: &'static str,
    detail: &'static str,
    actual: Option<u64>,
    maximum: Option<u64>,
}

impl ErrorContext {
    fn new(code: &'static str, detail: &'static str) -> Self {
        Self { code, detail, actual: None, maximum: None }
    }

    #[must_use]
    pub fn code(&self) -> &'static str {
        self.code
    }

    #[must_use]
    pub fn detail(&self) -> &'static str {
        self.detail
    }

    #[must_use]
    pub fn actual(&self) -> Option<u64> {
        self.actual
    }

    #[must_use]
    pub fn maximum(&self) -> Option<u64> {
        self.maximum
    }
}

impl fmt::Display for ErrorContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.code, self.detail)?;
        if let Some(actual) = self.actual {
            write!(f, " actual={actual}")?;
        }
        if let Some(maximum) = self.maximum {
            write!(f, " maximum={maximum}")?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
enum Catalog {
    #[error("{context}")]
    PkceVerifierInvalid { context: Box<ErrorContext> },
    #[error("{context}")]
    RedirectPathInvalid { context: Box<ErrorContext> },
    #[error("{context}")]
    ListenerBindFailed { context: Box<ErrorContext> },
    #[error("{context}")]
    ListenerIoFailed { context: Box<ErrorContext> },

    #[error("{context}")]
    ListenerRuntimeUnavailable { context: Box<ErrorContext> },
    #[error("{context}")]
    WaitTimeout { context: Box<ErrorContext> },
    #[error("{context}")]
    WaitCancelled { context: Box<ErrorContext> },
    #[error("{context}")]
    BrowserFailed { context: Box<ErrorContext> },
    #[error("{context}")]
    RedirectDenied { context: Box<ErrorContext> },
    #[error("{context}")]
    StateMismatch { context: Box<ErrorContext> },
    #[error("{context}")]
    RedirectMalformed { context: Box<ErrorContext> },

    #[error("{0}")]
    Support(unifs_support::Error),
}

#[derive(Clone, PartialEq, Eq, thiserror::Error)]
#[error(transparent)]
pub struct Error {
    inner: Catalog,
}

impl Error {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match &self.inner {
            Catalog::PkceVerifierInvalid { context }
            | Catalog::RedirectPathInvalid { context }
            | Catalog::ListenerBindFailed { context }
            | Catalog::ListenerIoFailed { context }
            | Catalog::ListenerRuntimeUnavailable { context }
            | Catalog::WaitTimeout { context }
            | Catalog::WaitCancelled { context }
            | Catalog::BrowserFailed { context }
            | Catalog::RedirectDenied { context }
            | Catalog::StateMismatch { context }
            | Catalog::RedirectMalformed { context } => context.code,
            Catalog::Support(inner) => inner.code(),
        }
    }

    #[must_use]
    pub fn detail(&self) -> &'static str {
        match &self.inner {
            Catalog::PkceVerifierInvalid { context }
            | Catalog::RedirectPathInvalid { context }
            | Catalog::ListenerBindFailed { context }
            | Catalog::ListenerIoFailed { context }
            | Catalog::ListenerRuntimeUnavailable { context }
            | Catalog::WaitTimeout { context }
            | Catalog::WaitCancelled { context }
            | Catalog::BrowserFailed { context }
            | Catalog::RedirectDenied { context }
            | Catalog::StateMismatch { context }
            | Catalog::RedirectMalformed { context } => context.detail,
            Catalog::Support(inner) => support_detail_token(inner.detail()),
        }
    }

    #[must_use]
    pub fn context(&self) -> Option<&ErrorContext> {
        match &self.inner {
            Catalog::PkceVerifierInvalid { context }
            | Catalog::RedirectPathInvalid { context }
            | Catalog::ListenerBindFailed { context }
            | Catalog::ListenerIoFailed { context }
            | Catalog::ListenerRuntimeUnavailable { context }
            | Catalog::WaitTimeout { context }
            | Catalog::WaitCancelled { context }
            | Catalog::BrowserFailed { context }
            | Catalog::RedirectDenied { context }
            | Catalog::StateMismatch { context }
            | Catalog::RedirectMalformed { context } => Some(context),
            Catalog::Support(_) => None,
        }
    }

    #[must_use]
    pub fn length(&self) -> Option<u64> {
        self.context().and_then(ErrorContext::actual)
    }

    #[must_use]
    pub fn max_redirect_path(&self) -> Option<u64> {
        self.context().and_then(ErrorContext::maximum).filter(|m| *m == REDIRECT_PATH_MAX)
    }

    #[must_use]
    pub fn pkce_verifier_invalid(detail: ErrorDetail, actual_length: usize) -> Self {
        Self {
            inner: Catalog::PkceVerifierInvalid {
                context: Box::new(
                    ErrorContext::new("oauth.pkce.verifier_invalid", detail.token())
                        .with_length(actual_length),
                ),
            },
        }
    }

    #[must_use]
    pub fn redirect_path_invalid(actual_length: usize) -> Self {
        Self {
            inner: Catalog::RedirectPathInvalid {
                context: Box::new(
                    ErrorContext::new("oauth.redirect.path_invalid", "redirect_path")
                        .with_length(actual_length)
                        .with_maximum(REDIRECT_PATH_MAX),
                ),
            },
        }
    }

    #[must_use]
    pub fn listener_bind_failed() -> Self {
        Self {
            inner: Catalog::ListenerBindFailed {
                context: Box::new(ErrorContext::new("oauth.listener.bind_failed", "bind")),
            },
        }
    }

    #[must_use]
    pub fn listener_io_failed() -> Self {
        Self {
            inner: Catalog::ListenerIoFailed {
                context: Box::new(ErrorContext::new("oauth.listener.io_failed", "accept")),
            },
        }
    }

    #[must_use]
    pub fn listener_runtime_unavailable() -> Self {
        Self {
            inner: Catalog::ListenerRuntimeUnavailable {
                context: Box::new(ErrorContext::new(
                    "oauth.listener.runtime_unavailable",
                    "runtime",
                )),
            },
        }
    }

    #[must_use]
    pub fn wait_timeout() -> Self {
        Self {
            inner: Catalog::WaitTimeout {
                context: Box::new(ErrorContext::new("oauth.wait.timeout", "timeout")),
            },
        }
    }

    #[must_use]
    pub fn wait_cancelled() -> Self {
        Self {
            inner: Catalog::WaitCancelled {
                context: Box::new(ErrorContext::new("oauth.wait.cancelled", "cancelled")),
            },
        }
    }

    #[must_use]
    pub fn browser_failed() -> Self {
        Self {
            inner: Catalog::BrowserFailed {
                context: Box::new(ErrorContext::new("oauth.browser.failed", "browser")),
            },
        }
    }

    #[must_use]
    pub fn redirect_denied() -> Self {
        Self {
            inner: Catalog::RedirectDenied {
                context: Box::new(ErrorContext::new("oauth.redirect.denied", "denied")),
            },
        }
    }

    #[must_use]
    pub fn state_mismatch() -> Self {
        Self {
            inner: Catalog::StateMismatch {
                context: Box::new(ErrorContext::new("oauth.redirect.state_mismatch", "state")),
            },
        }
    }

    #[must_use]
    pub fn redirect_malformed() -> Self {
        Self {
            inner: Catalog::RedirectMalformed {
                context: Box::new(ErrorContext::new("oauth.redirect.malformed", "malformed")),
            },
        }
    }
}

impl From<unifs_support::Error> for Error {
    fn from(inner: unifs_support::Error) -> Self {
        Self { inner: Catalog::Support(inner) }
    }
}

fn error_kind_of(error: &Error) -> ErrorKind {
    match &error.inner {
        Catalog::PkceVerifierInvalid { .. } | Catalog::RedirectPathInvalid { .. } => ErrorKind::Bug,
        Catalog::ListenerBindFailed { .. } | Catalog::ListenerIoFailed { .. } => {
            ErrorKind::Transient
        }
        Catalog::ListenerRuntimeUnavailable { .. } => ErrorKind::Bug,
        Catalog::WaitTimeout { .. }
        | Catalog::WaitCancelled { .. }
        | Catalog::BrowserFailed { .. }
        | Catalog::RedirectDenied { .. } => ErrorKind::UserActionRequired,
        Catalog::StateMismatch { .. } | Catalog::RedirectMalformed { .. } => ErrorKind::Integrity,
        Catalog::Support(inner) => inner.stable_kind(),
    }
}

impl ErrorKindOf for Error {
    fn error_kind_of(&self) -> ErrorKind {
        error_kind_of(self)
    }
}

impl Error {
    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        error_kind_of(self)
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl ErrorContext {
    fn with_length(self, actual: usize) -> Self {
        Self { actual: u64::try_from(actual).ok(), ..self }
    }

    fn with_maximum(self, maximum: u64) -> Self {
        Self { maximum: Some(maximum), ..self }
    }
}

fn support_detail_token(detail: unifs_support::ErrorDetail) -> &'static str {
    match detail {
        unifs_support::ErrorDetail::InvalidType => "invalid_type",
        unifs_support::ErrorDetail::OutOfRange => "out_of_range",
        unifs_support::ErrorDetail::RelationViolation => "relation_violation",
        unifs_support::ErrorDetail::Parse => "parse",
        unifs_support::ErrorDetail::InvalidTimestamp => "invalid_timestamp",
        unifs_support::ErrorDetail::EntropyUnavailable => "entropy_unavailable",
    }
}

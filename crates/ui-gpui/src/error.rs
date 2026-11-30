use types::ErrorKind;

use crate::catalog;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("ui.identifiers.exhausted")]
    IdentifiersExhausted,
    #[error("ui.dialogs.failed")]
    DialogsFailed,
    #[error("ui.clock.failed")]
    ClockFailed,
}

impl Error {
    pub fn code(self) -> &'static str {
        match self {
            Self::IdentifiersExhausted => "ui.identifiers.exhausted",
            Self::DialogsFailed => "ui.dialogs.failed",
            Self::ClockFailed => "ui.clock.failed",
        }
    }

    pub fn kind(self) -> ErrorKind {
        ErrorKind::Transient
    }

    pub fn message(self) -> &'static str {
        catalog::message_for_code(self.code()).unwrap_or(catalog::GENERIC_MESSAGE)
    }
}

#[cfg(test)]
mod tests;

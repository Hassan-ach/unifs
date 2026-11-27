#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod catalog;
mod command;
mod error;
mod secret;
mod version;

pub use catalog::MESSAGE_CATALOG;
pub use command::{
    classify_submission, Command, CommandEnvelope, CommandKind, IdempotencyKey, ReplayState,
};
pub use error::{ContextToken, ErrorCode, ErrorContext, ErrorDto, ProtocolError};
pub use secret::{RecoveryKeySet, SecretString};
pub use version::{ProtocolVersion, PROTOCOL_VERSION};

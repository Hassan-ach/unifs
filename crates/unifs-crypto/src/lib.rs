#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod error;
mod recovery;
mod secret;

pub use error::Error;
pub use recovery::{
    recovery_checksum, RecoveryKey, RECOVERY_PAYLOAD_LEN, RECOVERY_SYMBOL_COUNT, RECOVERY_TEXT_LEN,
};
pub use secret::{SecretBytes, SecretKey};

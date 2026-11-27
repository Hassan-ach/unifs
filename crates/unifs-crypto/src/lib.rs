#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod error;
mod key_schedule;
mod recovery;
mod secret;

pub use error::Error;
pub use key_schedule::{
    derive_envelope_key, derive_file_key, derive_recovery_copy_key, derive_recovery_lookup,
    validate_argon2_policy, Argon2Limits, Argon2Policy,
};
pub use recovery::{
    recovery_checksum, RecoveryKey, RECOVERY_PAYLOAD_LEN, RECOVERY_SYMBOL_COUNT, RECOVERY_TEXT_LEN,
};
pub use secret::{SecretBytes, SecretKey};

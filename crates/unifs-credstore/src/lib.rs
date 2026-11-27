#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
#![forbid(unsafe_code)]

mod secret;
mod slot;

pub use secret::{SecretBytes, MAX_SECRET_BYTES};
pub use slot::{CredentialSlot, SERVICE_NAME};

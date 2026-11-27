#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
#![forbid(unsafe_code)]

mod error;
mod secret;
mod slot;

pub use error::{Error, ErrorDetail};
pub use secret::{SecretBytes, MAX_SECRET_BYTES};
pub use slot::{CredentialSlot, SERVICE_NAME};

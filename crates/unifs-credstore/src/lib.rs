#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
#![forbid(unsafe_code)]

mod slot;

pub use slot::{CredentialSlot, SERVICE_NAME};

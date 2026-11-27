#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
#![forbid(unsafe_code)]

mod error;
mod memory;
mod secret;
mod slot;
mod store;

pub use error::{Error, ErrorDetail};
pub use memory::{CredStoreOperation, MemoryCredStore};
pub use secret::{SecretBytes, MAX_SECRET_BYTES};
pub use slot::{CredentialSlot, SERVICE_NAME};
pub use store::CredStore;

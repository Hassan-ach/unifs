#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
#![forbid(unsafe_code)]

mod error;
#[cfg(all(
    feature = "os-keyring",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
mod keyring_store;
mod memory;
mod secret;
mod slot;
mod store;

pub use error::{Error, ErrorDetail};
#[cfg(all(
    feature = "os-keyring",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
pub use keyring_store::KeyringCredStore;
pub use memory::{CredStoreOperation, MemoryCredStore};
pub use secret::{SecretBytes, MAX_SECRET_BYTES};
pub use slot::{CredentialSlot, SERVICE_NAME};
pub use store::CredStore;

#[cfg(all(
    test,
    feature = "os-keyring",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
mod unit_tests;

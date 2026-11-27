#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod error;
mod secret;

pub use error::Error;
pub use secret::{SecretBytes, SecretKey};

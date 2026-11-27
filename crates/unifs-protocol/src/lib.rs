#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod catalog;
mod version;

pub use catalog::MESSAGE_CATALOG;
pub use version::{ProtocolVersion, PROTOCOL_VERSION};

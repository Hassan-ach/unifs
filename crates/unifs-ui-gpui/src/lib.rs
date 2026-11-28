#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod catalog;
pub mod error;
pub mod ports;
pub mod state;

#[cfg(test)]
mod testing;

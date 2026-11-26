//! In-memory provider with fault injection.
//!
//! Behavior: [specs/unifs-provider-mock.md](../../specs/unifs-provider-mock.md).
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod clock;
mod download;
mod factory;
mod faults;
mod provider;
mod session;
mod state;
mod support;

pub use factory::{build_factory, MockFactory};

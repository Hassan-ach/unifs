#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)
)]

mod accounts;
mod builder;
mod commands;
mod commit;
mod dispatch;
mod error;
mod files;
mod ids;
mod objects;
mod ops;
mod ports;
mod progress;
mod queries;
mod state;
mod storage_adapters;
mod sync_flow;
mod sync_task;
mod vault_flow;

pub use builder::{UnifsApp, UnifsAppBuilder};
pub use error::AppError;
pub use ports::{AppRng, Browser, LocalFiles, SystemBrowser, SystemClock, SystemFiles, SystemRng};

#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)
)]

mod accounts;
mod backup;
mod bootstrap;
mod builder;
mod commands;
mod commit;
mod compaction;
mod config_file;
mod dispatch;
mod envelope_guard;
mod error;
mod files;
mod ids;
mod journal_codec;
mod maintenance;
mod master_move;
mod migration;
mod objects;
mod ops;
mod ports;
mod progress;
mod queries;
mod recovery;
mod sleep;
mod state;
mod storage_adapters;
mod sync_flow;
mod sync_task;
mod vault_common;
mod vault_create;
mod vault_flow;
mod vault_rebind;
mod vault_rebuild;
mod vault_recovery;
mod vault_rotation;

#[cfg(test)]
mod unit_tests;

pub use bootstrap::{bootstrap_daemon, BootstrapResult};
pub use builder::{UnifsApp, UnifsAppBuilder};
pub use config_file::{
    config_path, data_dir, load_config, load_config_from, ConfigWarning, LoadedConfig,
};
pub use error::AppError;
pub use ports::{
    AppRng, Browser, DecodedVideoFrame, LocalFiles, ReadHandle, SystemBrowser, SystemClock,
    SystemFiles, SystemRng, VideoFrameDecoder, WriteHandle,
};
pub use recovery::RecoveryReport;
pub use sleep::sleep_ms;

pub fn encode_storage_journal(record: &storage::JournalRecord) -> Result<Vec<u8>, AppError> {
    journal_codec::encode(record)
}

pub fn encode_key_journal_payload(state: &str, lookup_ids: &[String]) -> Result<Vec<u8>, AppError> {
    journal_codec::encode_key_journal(state, lookup_ids)
}

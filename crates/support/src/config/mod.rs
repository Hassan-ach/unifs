use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::error::Error;

mod fields;
mod resolve;
mod wire;

use fields::FIELDS;
use resolve::{resolve_field, FieldResolved};
use wire::AppConfigWire;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigValue {
    U32(u32),
    U64(u64),
    I32(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundedU32 {
    min: u32,
    max: u32,
}

impl BoundedU32 {
    fn new(min: u32, max: u32) -> Self {
        Self { min, max }
    }

    #[must_use]
    pub fn min(&self) -> u32 {
        self.min
    }

    #[must_use]
    pub fn max(&self) -> u32 {
        self.max
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "AppConfigWire")]
pub struct AppConfig {
    argon2_memory_kib: u32,
    argon2_iterations: u32,
    argon2_parallelism: u32,
    container_segment_size: u32,
    transport_piece_size: u32,
    transport_concurrency_per_account: u32,
    transport_max_retries: u32,
    transport_backoff_base: u64,
    transport_backoff_cap: u64,
    placement_headroom: u64,
    sync_poll_interval: u64,
    orphan_safety_window: u64,
    vault_decode_limit_bytes: u64,
    vault_object_limit_bytes: u64,
    compaction_max_records: u32,
    compaction_max_age: u64,
    compaction_keep_snapshots: u32,
    compression_zstd_level: i32,
    thumbnail_max_edge: u32,
    bus_progress_max_rate: u32,
}

impl AppConfig {
    #[must_use]
    pub fn defaults() -> Self {
        Self {
            argon2_memory_kib: 65_536,
            argon2_iterations: 3,
            argon2_parallelism: 4,
            container_segment_size: 1_048_576,
            transport_piece_size: 8_388_608,
            transport_concurrency_per_account: 3,
            transport_max_retries: 5,
            transport_backoff_base: 500,
            transport_backoff_cap: 60_000,
            placement_headroom: 104_857_600,
            sync_poll_interval: 60_000,
            orphan_safety_window: 86_400_000,
            vault_decode_limit_bytes: 134_217_728,
            vault_object_limit_bytes: 268_435_456,
            compaction_max_records: 100,
            compaction_max_age: 604_800_000,
            compaction_keep_snapshots: 3,
            compression_zstd_level: 3,
            thumbnail_max_edge: 160,
            bus_progress_max_rate: 10,
        }
    }

    #[must_use]
    pub fn argon2_memory_kib(&self) -> u32 {
        self.argon2_memory_kib
    }

    #[must_use]
    pub fn argon2_iterations(&self) -> u32 {
        self.argon2_iterations
    }

    #[must_use]
    pub fn argon2_parallelism(&self) -> u32 {
        self.argon2_parallelism
    }

    #[must_use]
    pub fn container_segment_size(&self) -> u32 {
        self.container_segment_size
    }

    #[must_use]
    pub fn transport_piece_size(&self) -> u32 {
        self.transport_piece_size
    }

    #[must_use]
    pub fn transport_concurrency_per_account(&self) -> u32 {
        self.transport_concurrency_per_account
    }

    #[must_use]
    pub fn transport_max_retries(&self) -> u32 {
        self.transport_max_retries
    }

    #[must_use]
    pub fn transport_backoff_base(&self) -> u64 {
        self.transport_backoff_base
    }

    #[must_use]
    pub fn transport_backoff_cap(&self) -> u64 {
        self.transport_backoff_cap
    }

    #[must_use]
    pub fn placement_headroom(&self) -> u64 {
        self.placement_headroom
    }

    #[must_use]
    pub fn sync_poll_interval(&self) -> u64 {
        self.sync_poll_interval
    }

    #[must_use]
    pub fn orphan_safety_window(&self) -> u64 {
        self.orphan_safety_window
    }

    #[must_use]
    pub fn vault_decode_limit_bytes(&self) -> u64 {
        self.vault_decode_limit_bytes
    }

    #[must_use]
    pub fn vault_object_limit_bytes(&self) -> u64 {
        self.vault_object_limit_bytes
    }

    #[must_use]
    pub fn compaction_max_records(&self) -> u32 {
        self.compaction_max_records
    }

    #[must_use]
    pub fn compaction_max_age(&self) -> u64 {
        self.compaction_max_age
    }

    #[must_use]
    pub fn compaction_keep_snapshots(&self) -> u32 {
        self.compaction_keep_snapshots
    }

    #[must_use]
    pub fn compression_zstd_level(&self) -> i32 {
        self.compression_zstd_level
    }

    #[must_use]
    pub fn thumbnail_max_edge(&self) -> u32 {
        self.thumbnail_max_edge
    }

    #[must_use]
    pub fn bus_progress_max_rate(&self) -> u32 {
        self.bus_progress_max_rate
    }
}

#[must_use]
pub fn argon2_bounds(_config: &AppConfig) -> (BoundedU32, BoundedU32, BoundedU32) {
    (BoundedU32::new(19_456, 524_288), BoundedU32::new(2, 10), BoundedU32::new(1, 16))
}

pub fn build_config<S: AsRef<str>>(
    supplied: impl IntoIterator<Item = (S, ConfigValue)>,
) -> Result<AppConfig, Error> {
    let map: HashMap<String, ConfigValue> =
        supplied.into_iter().map(|(key, value)| (key.as_ref().to_owned(), value)).collect();
    let mut config = AppConfig::defaults();
    for spec in FIELDS {
        let value = resolve_field(spec, &map)?;
        (spec.setter)(&mut config, value)?;
    }
    if config.transport_backoff_base > config.transport_backoff_cap {
        return Err(Error::relation_violation());
    }
    Ok(config)
}

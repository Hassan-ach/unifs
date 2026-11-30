use serde::Deserialize;

use crate::error::Error;

use super::{build_config, AppConfig, ConfigValue};

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct AppConfigWire {
    argon2: Argon2Wire,
    container: ContainerWire,
    transport: TransportWire,
    placement: PlacementWire,
    sync: SyncWire,
    orphan: OrphanWire,
    compaction: CompactionWire,
    compression: CompressionWire,
    thumbnail: ThumbnailWire,
    bus: BusWire,
    vault: VaultWire,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Argon2Wire {
    memory_kib: Option<u32>,
    iterations: Option<u32>,
    parallelism: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ContainerWire {
    segment_size: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct TransportWire {
    piece_size: Option<u32>,
    concurrency_per_account: Option<u32>,
    max_retries: Option<u32>,
    backoff_base: Option<u64>,
    backoff_cap: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct PlacementWire {
    headroom: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SyncWire {
    poll_interval: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct OrphanWire {
    safety_window: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct CompactionWire {
    max_records: Option<u32>,
    max_age: Option<u64>,
    keep_snapshots: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct CompressionWire {
    zstd_level: Option<i32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ThumbnailWire {
    max_edge: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct VaultWire {
    decode_limit_bytes: Option<u64>,
    object_limit_bytes: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct BusWire {
    progress_max_rate: Option<u32>,
}

impl TryFrom<AppConfigWire> for AppConfig {
    type Error = Error;

    fn try_from(wire: AppConfigWire) -> Result<Self, Self::Error> {
        let mut supplied = Vec::new();
        push_u32(&mut supplied, "argon2.memory_kib", wire.argon2.memory_kib);
        push_u32(&mut supplied, "argon2.iterations", wire.argon2.iterations);
        push_u32(&mut supplied, "argon2.parallelism", wire.argon2.parallelism);
        push_u32(&mut supplied, "container.segment_size", wire.container.segment_size);
        push_u32(&mut supplied, "transport.piece_size", wire.transport.piece_size);
        push_u32(
            &mut supplied,
            "transport.concurrency_per_account",
            wire.transport.concurrency_per_account,
        );
        push_u32(&mut supplied, "transport.max_retries", wire.transport.max_retries);
        push_u64(&mut supplied, "transport.backoff_base", wire.transport.backoff_base);
        push_u64(&mut supplied, "transport.backoff_cap", wire.transport.backoff_cap);
        push_u64(&mut supplied, "placement.headroom", wire.placement.headroom);
        push_u64(&mut supplied, "sync.poll_interval", wire.sync.poll_interval);
        push_u64(&mut supplied, "orphan.safety_window", wire.orphan.safety_window);
        push_u64(&mut supplied, "vault.decode_limit_bytes", wire.vault.decode_limit_bytes);
        push_u64(&mut supplied, "vault.object_limit_bytes", wire.vault.object_limit_bytes);
        push_u32(&mut supplied, "compaction.max_records", wire.compaction.max_records);
        push_u64(&mut supplied, "compaction.max_age", wire.compaction.max_age);
        push_u32(&mut supplied, "compaction.keep_snapshots", wire.compaction.keep_snapshots);
        push_i32(&mut supplied, "compression.zstd_level", wire.compression.zstd_level);
        push_u32(&mut supplied, "thumbnail.max_edge", wire.thumbnail.max_edge);
        push_u32(&mut supplied, "bus.progress_max_rate", wire.bus.progress_max_rate);
        build_config(supplied)
    }
}

fn push_u32(supplied: &mut Vec<(&str, ConfigValue)>, key: &'static str, value: Option<u32>) {
    if let Some(value) = value {
        supplied.push((key, ConfigValue::U32(value)));
    }
}

fn push_u64(supplied: &mut Vec<(&str, ConfigValue)>, key: &'static str, value: Option<u64>) {
    if let Some(value) = value {
        supplied.push((key, ConfigValue::U64(value)));
    }
}

fn push_i32(supplied: &mut Vec<(&str, ConfigValue)>, key: &'static str, value: Option<i32>) {
    if let Some(value) = value {
        supplied.push((key, ConfigValue::I32(value)));
    }
}

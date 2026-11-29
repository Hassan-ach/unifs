use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::error::Error;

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

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct AppConfigWire {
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

#[derive(Debug, Clone, Copy)]
struct FieldSpec {
    key_path: &'static str,
    kind: FieldKind,
    default_u32: u32,
    default_u64: u64,
    default_i32: i32,
    min_u32: u32,
    max_u32: u32,
    min_u64: u64,
    max_u64: u64,
    min_i32: i32,
    max_i32: i32,
    setter: FieldSetter,
}

type FieldSetter = fn(&mut AppConfig, FieldResolved) -> Result<(), Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FieldKind {
    U32,
    U64,
    I32,
}

macro_rules! setter {
    ($name:ident, $field:ident, $variant:ident, $key:literal) => {
        fn $name(config: &mut AppConfig, value: FieldResolved) -> Result<(), Error> {
            match value {
                FieldResolved::$variant(v) => {
                    config.$field = v;
                    Ok(())
                }
                _ => Err(Error::invalid_type($key)),
            }
        }
    };
}

setter!(set_argon2_memory_kib, argon2_memory_kib, U32, "argon2.memory_kib");
setter!(set_argon2_iterations, argon2_iterations, U32, "argon2.iterations");
setter!(set_argon2_parallelism, argon2_parallelism, U32, "argon2.parallelism");
setter!(set_container_segment_size, container_segment_size, U32, "container.segment_size");
setter!(set_transport_piece_size, transport_piece_size, U32, "transport.piece_size");
setter!(
    set_transport_concurrency_per_account,
    transport_concurrency_per_account,
    U32,
    "transport.concurrency_per_account"
);
setter!(set_transport_max_retries, transport_max_retries, U32, "transport.max_retries");
setter!(set_transport_backoff_base, transport_backoff_base, U64, "transport.backoff_base");
setter!(set_transport_backoff_cap, transport_backoff_cap, U64, "transport.backoff_cap");
setter!(set_placement_headroom, placement_headroom, U64, "placement.headroom");
setter!(set_sync_poll_interval, sync_poll_interval, U64, "sync.poll_interval");
setter!(set_orphan_safety_window, orphan_safety_window, U64, "orphan.safety_window");
setter!(set_vault_decode_limit_bytes, vault_decode_limit_bytes, U64, "vault.decode_limit_bytes");
setter!(set_vault_object_limit_bytes, vault_object_limit_bytes, U64, "vault.object_limit_bytes");
setter!(set_compaction_max_records, compaction_max_records, U32, "compaction.max_records");
setter!(set_compaction_max_age, compaction_max_age, U64, "compaction.max_age");
setter!(set_compaction_keep_snapshots, compaction_keep_snapshots, U32, "compaction.keep_snapshots");
setter!(set_compression_zstd_level, compression_zstd_level, I32, "compression.zstd_level");
setter!(set_thumbnail_max_edge, thumbnail_max_edge, U32, "thumbnail.max_edge");
setter!(set_bus_progress_max_rate, bus_progress_max_rate, U32, "bus.progress_max_rate");

const FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key_path: "argon2.memory_kib",
        kind: FieldKind::U32,
        default_u32: 65_536,
        default_u64: 0,
        default_i32: 0,
        min_u32: 19_456,
        max_u32: 524_288,
        min_u64: 0,
        max_u64: 0,
        min_i32: 0,
        max_i32: 0,
        setter: set_argon2_memory_kib,
    },
    FieldSpec {
        key_path: "argon2.iterations",
        kind: FieldKind::U32,
        default_u32: 3,
        default_u64: 0,
        default_i32: 0,
        min_u32: 2,
        max_u32: 10,
        min_u64: 0,
        max_u64: 0,
        min_i32: 0,
        max_i32: 0,
        setter: set_argon2_iterations,
    },
    FieldSpec {
        key_path: "argon2.parallelism",
        kind: FieldKind::U32,
        default_u32: 4,
        default_u64: 0,
        default_i32: 0,
        min_u32: 1,
        max_u32: 16,
        min_u64: 0,
        max_u64: 0,
        min_i32: 0,
        max_i32: 0,
        setter: set_argon2_parallelism,
    },
    FieldSpec {
        key_path: "container.segment_size",
        kind: FieldKind::U32,
        default_u32: 1_048_576,
        default_u64: 0,
        default_i32: 0,
        min_u32: 1,
        max_u32: 16_777_216,
        min_u64: 0,
        max_u64: 0,
        min_i32: 0,
        max_i32: 0,
        setter: set_container_segment_size,
    },
    FieldSpec {
        key_path: "transport.piece_size",
        kind: FieldKind::U32,
        default_u32: 8_388_608,
        default_u64: 0,
        default_i32: 0,
        min_u32: 1,
        max_u32: u32::MAX,
        min_u64: 0,
        max_u64: 0,
        min_i32: 0,
        max_i32: 0,
        setter: set_transport_piece_size,
    },
    FieldSpec {
        key_path: "transport.concurrency_per_account",
        kind: FieldKind::U32,
        default_u32: 3,
        default_u64: 0,
        default_i32: 0,
        min_u32: 1,
        max_u32: 64,
        min_u64: 0,
        max_u64: 0,
        min_i32: 0,
        max_i32: 0,
        setter: set_transport_concurrency_per_account,
    },
    FieldSpec {
        key_path: "transport.max_retries",
        kind: FieldKind::U32,
        default_u32: 5,
        default_u64: 0,
        default_i32: 0,
        min_u32: 0,
        max_u32: 255,
        min_u64: 0,
        max_u64: 0,
        min_i32: 0,
        max_i32: 0,
        setter: set_transport_max_retries,
    },
    FieldSpec {
        key_path: "transport.backoff_base",
        kind: FieldKind::U64,
        default_u32: 0,
        default_u64: 500,
        default_i32: 0,
        min_u32: 0,
        max_u32: 0,
        min_u64: 1,
        max_u64: 86_400_000,
        min_i32: 0,
        max_i32: 0,
        setter: set_transport_backoff_base,
    },
    FieldSpec {
        key_path: "transport.backoff_cap",
        kind: FieldKind::U64,
        default_u32: 0,
        default_u64: 60_000,
        default_i32: 0,
        min_u32: 0,
        max_u32: 0,
        min_u64: 1,
        max_u64: 86_400_000,
        min_i32: 0,
        max_i32: 0,
        setter: set_transport_backoff_cap,
    },
    FieldSpec {
        key_path: "placement.headroom",
        kind: FieldKind::U64,
        default_u32: 0,
        default_u64: 104_857_600,
        default_i32: 0,
        min_u32: 0,
        max_u32: 0,
        min_u64: 0,
        max_u64: u64::MAX,
        min_i32: 0,
        max_i32: 0,
        setter: set_placement_headroom,
    },
    FieldSpec {
        key_path: "sync.poll_interval",
        kind: FieldKind::U64,
        default_u32: 0,
        default_u64: 60_000,
        default_i32: 0,
        min_u32: 0,
        max_u32: 0,
        min_u64: 1,
        max_u64: 86_400_000,
        min_i32: 0,
        max_i32: 0,
        setter: set_sync_poll_interval,
    },
    FieldSpec {
        key_path: "orphan.safety_window",
        kind: FieldKind::U64,
        default_u32: 0,
        default_u64: 86_400_000,
        default_i32: 0,
        min_u32: 0,
        max_u32: 0,
        min_u64: 0,
        max_u64: u64::MAX,
        min_i32: 0,
        max_i32: 0,
        setter: set_orphan_safety_window,
    },
    FieldSpec {
        key_path: "vault.decode_limit_bytes",
        kind: FieldKind::U64,
        default_u32: 0,
        default_u64: 134_217_728,
        default_i32: 0,
        min_u32: 0,
        max_u32: 0,
        min_u64: 1_048_576,
        max_u64: 17_179_869_184,
        min_i32: 0,
        max_i32: 0,
        setter: set_vault_decode_limit_bytes,
    },
    FieldSpec {
        key_path: "vault.object_limit_bytes",
        kind: FieldKind::U64,
        default_u32: 0,
        default_u64: 268_435_456,
        default_i32: 0,
        min_u32: 0,
        max_u32: 0,
        min_u64: 1_048_576,
        max_u64: 17_179_869_184,
        min_i32: 0,
        max_i32: 0,
        setter: set_vault_object_limit_bytes,
    },
    FieldSpec {
        key_path: "compaction.max_records",
        kind: FieldKind::U32,
        default_u32: 100,
        default_u64: 0,
        default_i32: 0,
        min_u32: 1,
        max_u32: 1_000_000,
        min_u64: 0,
        max_u64: 0,
        min_i32: 0,
        max_i32: 0,
        setter: set_compaction_max_records,
    },
    FieldSpec {
        key_path: "compaction.max_age",
        kind: FieldKind::U64,
        default_u32: 0,
        default_u64: 604_800_000,
        default_i32: 0,
        min_u32: 0,
        max_u32: 0,
        min_u64: 1,
        max_u64: u64::MAX,
        min_i32: 0,
        max_i32: 0,
        setter: set_compaction_max_age,
    },
    FieldSpec {
        key_path: "compaction.keep_snapshots",
        kind: FieldKind::U32,
        default_u32: 3,
        default_u64: 0,
        default_i32: 0,
        min_u32: 1,
        max_u32: 100,
        min_u64: 0,
        max_u64: 0,
        min_i32: 0,
        max_i32: 0,
        setter: set_compaction_keep_snapshots,
    },
    FieldSpec {
        key_path: "compression.zstd_level",
        kind: FieldKind::I32,
        default_u32: 0,
        default_u64: 0,
        default_i32: 3,
        min_u32: 0,
        max_u32: 0,
        min_u64: 0,
        max_u64: 0,
        min_i32: 1,
        max_i32: 22,
        setter: set_compression_zstd_level,
    },
    FieldSpec {
        key_path: "thumbnail.max_edge",
        kind: FieldKind::U32,
        default_u32: 160,
        default_u64: 0,
        default_i32: 0,
        min_u32: 1,
        max_u32: 4096,
        min_u64: 0,
        max_u64: 0,
        min_i32: 0,
        max_i32: 0,
        setter: set_thumbnail_max_edge,
    },
    FieldSpec {
        key_path: "bus.progress_max_rate",
        kind: FieldKind::U32,
        default_u32: 10,
        default_u64: 0,
        default_i32: 0,
        min_u32: 1,
        max_u32: 1000,
        min_u64: 0,
        max_u64: 0,
        min_i32: 0,
        max_i32: 0,
        setter: set_bus_progress_max_rate,
    },
];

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

fn resolve_field(
    spec: &FieldSpec,
    supplied: &HashMap<String, ConfigValue>,
) -> Result<FieldResolved, Error> {
    match supplied.get(spec.key_path) {
        None => Ok(FieldResolved::from_defaults(spec)),
        Some(value) => match (spec.kind, value) {
            (FieldKind::U32, ConfigValue::U32(v)) => validate_u32(spec, *v),
            (FieldKind::U64, ConfigValue::U64(v)) => validate_u64(spec, *v),
            (FieldKind::I32, ConfigValue::I32(v)) => validate_i32(spec, *v),
            _ => Err(Error::invalid_type(spec.key_path)),
        },
    }
}

#[derive(Debug, Clone, Copy)]
enum FieldResolved {
    U32(u32),
    U64(u64),
    I32(i32),
}

impl FieldResolved {
    fn from_defaults(spec: &FieldSpec) -> Self {
        match spec.kind {
            FieldKind::U32 => Self::U32(spec.default_u32),
            FieldKind::U64 => Self::U64(spec.default_u64),
            FieldKind::I32 => Self::I32(spec.default_i32),
        }
    }
}

fn validate_u32(spec: &FieldSpec, value: u32) -> Result<FieldResolved, Error> {
    if (spec.min_u32..=spec.max_u32).contains(&value) {
        Ok(FieldResolved::U32(value))
    } else {
        Err(Error::out_of_range(spec.key_path, u64::from(spec.min_u32), u64::from(spec.max_u32)))
    }
}

fn validate_u64(spec: &FieldSpec, value: u64) -> Result<FieldResolved, Error> {
    if (spec.min_u64..=spec.max_u64).contains(&value) {
        Ok(FieldResolved::U64(value))
    } else {
        Err(Error::out_of_range(spec.key_path, spec.min_u64, spec.max_u64))
    }
}

fn validate_i32(spec: &FieldSpec, value: i32) -> Result<FieldResolved, Error> {
    if (spec.min_i32..=spec.max_i32).contains(&value) {
        Ok(FieldResolved::I32(value))
    } else {
        Err(Error::out_of_range(
            spec.key_path,
            i64::from(spec.min_i32) as u64,
            i64::from(spec.max_i32) as u64,
        ))
    }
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

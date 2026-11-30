use crate::error::Error;

use super::{AppConfig, FieldResolved};

#[derive(Debug, Clone, Copy)]
pub(super) struct FieldSpec {
    pub(super) key_path: &'static str,
    pub(super) kind: FieldKind,
    pub(super) default_u32: u32,
    pub(super) default_u64: u64,
    pub(super) default_i32: i32,
    pub(super) min_u32: u32,
    pub(super) max_u32: u32,
    pub(super) min_u64: u64,
    pub(super) max_u64: u64,
    pub(super) min_i32: i32,
    pub(super) max_i32: i32,
    pub(super) setter: FieldSetter,
}

pub(super) type FieldSetter = fn(&mut AppConfig, FieldResolved) -> Result<(), Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FieldKind {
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

pub(super) const FIELDS: &[FieldSpec] = &[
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

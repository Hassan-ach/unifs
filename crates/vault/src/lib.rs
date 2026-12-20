#![cfg_attr(test, allow(clippy::unwrap_used))]

mod cbor;
mod compaction;
mod error;
mod mirror;
mod names;
mod payload;
mod state;
mod stored;
mod thumbnail_budget;

pub use compaction::{plan_compaction, CompactionPlan, CompactionPolicy, SnapshotRef};
pub use error::Error;
pub use mirror::{plan_mirror, MirrorPlan};
pub use names::{
    ChangeRecordName, EnvelopeObjectName, SnapshotObjectName, VaultObjectKind, VaultObjectName,
};
pub use payload::{
    decode_change_record_payload, decode_snapshot_payload, encode_change_record_payload,
    encode_snapshot_payload,
};
pub use state::{replay, PendingOpsSummary, VaultState};
pub use stored::{
    decode_change_record, decode_snapshot, encode_change_record, encode_snapshot, DecodeLimits,
    EncodeOptions,
};
pub use thumbnail_budget::{
    change_record_inline_thumbnail_bytes, snapshot_inline_thumbnail_bytes,
    INLINE_THUMBNAIL_BUDGET_BYTES,
};

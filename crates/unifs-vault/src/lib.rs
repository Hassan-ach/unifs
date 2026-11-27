#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod cbor;
mod error;
mod names;
mod payload;

pub use error::Error;
pub use names::{
    ChangeRecordName, EnvelopeObjectName, SnapshotObjectName, VaultObjectKind, VaultObjectName,
};
pub use payload::{
    decode_change_record_payload, decode_snapshot_payload, encode_change_record_payload,
    encode_snapshot_payload,
};

//! IDs, domain types, vault operation types, shared value types. No I/O.
//!
//! Detailed behavior: [specs/unifs-types.md](../../specs/unifs-types.md).
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod change_record;
mod config;
mod enums;
mod error;
mod hash;
mod id;
mod records;
mod scalar;
mod serde_byte_vec;
mod serde_uuid;
mod text;
mod time;
mod validate;
mod vault_op;

pub use change_record::ChangeRecordHeader;
pub use config::{StorageConfig, StorageConfigPatch, DEFAULT_SEGMENT_SIZE_BYTES};
pub use enums::{
    AccountRole, AccountStatus, EncryptionMode, NodeKind, NodeStatus, PartStatus,
    PendingVaultOpKind, ProviderChecksumAlg, ProviderId, RotationScope,
};
pub use error::{Error, ErrorDetail, ErrorKind};
pub use hash::{AppHash, ProviderHash};
pub use id::{
    AccountId, BindingId, CloudObjectName, DeviceId, FileId, LookupId, NodeId, ProviderObjectId,
    RequestId, VaultId,
};
pub use records::{
    AccountRecord, AccountRecordPatch, MediaMetadata, NodeRecord, NodeRecordPatch, PartRecord,
    PendingVaultOpSummary, SnapshotPayload, THUMBNAIL_MAX_BYTES,
};
pub use scalar::{EnvelopeRevision, KeyVersion, PartIndex, VaultFormatVersion, VaultRevision};
pub use time::{ProviderTimestamp, Timestamp};
pub use validate::ValidateShape;
pub use vault_op::VaultOp;

#[cfg(test)]
mod unit_tests;

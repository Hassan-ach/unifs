#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod error;
mod names;

pub use error::Error;
pub use names::{
    ChangeRecordName, EnvelopeObjectName, SnapshotObjectName, VaultObjectKind, VaultObjectName,
};

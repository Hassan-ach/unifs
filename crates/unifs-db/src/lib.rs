#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod codec;
mod database;
mod error;
mod model;
mod schema;

pub use database::Database;
pub use error::{Error, ErrorDetail};
pub use model::{
    ApplyOutcome, JournalEntry, JournalKind, JournalState, NodeRow, Projection, RebuildOutcome,
    Reservation, RotationMarker, SearchHit, SyncState, ThumbnailAsset,
};

#[cfg(test)]
mod unit_tests;

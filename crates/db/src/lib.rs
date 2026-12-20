#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod apply;
mod codec;
mod control;
mod database;
mod error;
mod model;
mod rebuild;
mod records;
mod schema;
mod search;

pub use database::Database;
pub use error::{Error, ErrorDetail};
pub use model::{
    ApplyOutcome, JournalEntry, JournalKind, JournalState, NodeRow, Projection, RebuildOutcome,
    Reservation, RotationMarker, SearchHit, SyncState, ThumbnailAsset, JOURNAL_RETAINED_ROWS,
};

#[cfg(test)]
mod unit_tests;

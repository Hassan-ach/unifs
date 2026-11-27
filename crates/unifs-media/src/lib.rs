#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod error;
mod policy;

pub use error::{Error, ErrorDetail};
pub use policy::{
    ThumbnailPolicy, MAX_THUMBNAIL_BYTES, MAX_THUMBNAIL_EDGE, MIN_THUMBNAIL_BYTES,
    MIN_THUMBNAIL_EDGE,
};

#[cfg(test)]
mod unit_tests;

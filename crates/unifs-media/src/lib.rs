#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod error;
mod policy;
mod probe;

pub use error::{Error, ErrorDetail};
pub use policy::{
    ThumbnailPolicy, MAX_THUMBNAIL_BYTES, MAX_THUMBNAIL_EDGE, MIN_THUMBNAIL_BYTES,
    MIN_THUMBNAIL_EDGE,
};
pub use probe::{
    detect_mime, probe_media, MediaKind, MediaProbe, MAX_DECODE_ALLOC_BYTES, MAX_SOURCE_EDGE,
    MAX_SOURCE_PIXELS,
};

#[cfg(test)]
mod unit_tests;

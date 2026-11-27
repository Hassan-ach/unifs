use std::num::{NonZeroU32, NonZeroUsize};

use unifs_types::THUMBNAIL_MAX_BYTES;

use crate::error::Error;

pub const MIN_THUMBNAIL_EDGE: u32 = 1;
pub const MAX_THUMBNAIL_EDGE: u32 = 4096;
pub const MIN_THUMBNAIL_BYTES: usize = 1024;
pub const MAX_THUMBNAIL_BYTES: usize = THUMBNAIL_MAX_BYTES;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ThumbnailPolicy {
    max_edge: NonZeroU32,
    max_bytes: NonZeroUsize,
}

impl ThumbnailPolicy {
    pub fn from_config(max_edge: u32) -> Result<Self, Error> {
        Self::new(max_edge, MAX_THUMBNAIL_BYTES)
    }

    pub fn new(max_edge: u32, max_bytes: usize) -> Result<Self, Error> {
        let edge = NonZeroU32::new(max_edge)
            .filter(|edge| edge.get() <= MAX_THUMBNAIL_EDGE)
            .ok_or_else(Error::policy_edge)?;
        let bytes = NonZeroUsize::new(max_bytes)
            .filter(|bytes| (MIN_THUMBNAIL_BYTES..=MAX_THUMBNAIL_BYTES).contains(&bytes.get()))
            .ok_or_else(Error::policy_budget)?;
        Ok(Self { max_edge: edge, max_bytes: bytes })
    }

    #[must_use]
    pub fn max_edge(&self) -> u32 {
        self.max_edge.get()
    }

    #[must_use]
    pub fn max_bytes(&self) -> usize {
        self.max_bytes.get()
    }
}

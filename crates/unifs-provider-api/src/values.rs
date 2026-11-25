//! Accepted provider value types (specs/unifs-provider-api.md §5).

use std::fmt;

pub const OBJECT_NAME_MAX_LEN: usize = 255;
pub const MIME_TYPE_MAX_LEN: usize = 255;
pub const BROWSER_URL_MAX_LEN: usize = 4096;

/// A validated object name (spec §5.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ObjectName(Vec<u8>);

impl ObjectName {
    pub(crate) fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, crate::Error> {
        crate::validate::validate_object_name(bytes)
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// A validated caller-supplied MIME type (spec §5.1, blueprint §7.2).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MimeType(Vec<u8>);

impl MimeType {
    pub(crate) fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, crate::Error> {
        crate::validate::validate_mime_type(bytes)
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// A validated authorization URL. Never rendered in logs or errors.
#[derive(Clone, PartialEq, Eq)]
pub struct BrowserUrl(Vec<u8>);

impl BrowserUrl {
    pub(crate) fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, crate::Error> {
        crate::validate::validate_browser_url(bytes)
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for BrowserUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

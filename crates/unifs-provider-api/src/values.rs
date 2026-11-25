//! Accepted provider value types (specs/unifs-provider-api.md §5).

use std::fmt;

use unifs_types::{ProviderChecksumAlg, ProviderHash, ProviderTimestamp};

pub const OBJECT_NAME_MAX_LEN: usize = 255;
pub const MIME_TYPE_MAX_LEN: usize = 255;
pub const BROWSER_URL_MAX_LEN: usize = 4096;
pub const DISPLAY_IDENTIFIER_MAX_CHARS: usize = 320;
pub const PAGE_SIZE_MAX: u64 = 1000;
pub const PAGE_TOKEN_MAX_LEN: usize = 1024;
pub const DOWNLOAD_CHUNK_MAX: u64 = 16_777_216;

/// Non-secret account label (specs/unifs-types.md §5.5, user decision).
#[derive(Clone, PartialEq, Eq)]
pub struct DisplayIdentifier(String);

impl DisplayIdentifier {
    pub(crate) fn new(text: String) -> Self {
        Self(text)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for DisplayIdentifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("display_identifier:[redacted]")
    }
}

/// In-memory quota limit and known usage (spec §5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuotaState {
    Finite { total_bytes: u64, used_bytes: u64 },
    Unlimited { used_bytes: u64 },
    Unknown { used_bytes: Option<u64> },
}

/// A validated list request (spec §5.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRequest {
    pub page_size: u64,
    pub page_token: Option<String>,
}

/// One validated list result (spec §5.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListPage {
    pub items: Vec<ObjectInfo>,
    pub next_token: Option<String>,
}

/// An optional download window requested by the caller (spec §5.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ByteRange {
    pub start: u64,
    pub max_len: u64,
}

/// The resolved download body contract (spec §5.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadPlan {
    Empty,
    Window { start: u64, max_len: u64 },
}

/// Capabilities a provider reports for one connected account (spec §5.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities {
    pub piece_alignment: u64,
    pub checksum_algorithm: ProviderChecksumAlg,
    pub range_reads: bool,
}

/// Remote object metadata (spec §5.4). Byte fields arrive untrusted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectInfo {
    pub provider_object_id: Vec<u8>,
    pub name: Vec<u8>,
    pub size: u64,
    pub created_at: ProviderTimestamp,
    pub modified_at: ProviderTimestamp,
    pub checksum: Option<ProviderHash>,
}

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

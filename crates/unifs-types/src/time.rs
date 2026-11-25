//! Timestamp types (specs/unifs-types.md §5.3).

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

use crate::error::Error;
use crate::validate::ValidateShape;

const MIN_MS: i64 = 0; // 1970-01-01
const MAX_MS: i64 = 32_503_680_000_000; // 3000-01-01 approximate

/// UTC timestamp in milliseconds since the Unix epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Timestamp {
    pub unix_ms: i64,
}

impl Timestamp {
    /// Rejects instants before 1970-01-01 or after 3000-01-01.
    pub fn validate_in(&self, record: &'static str, field: &'static str) -> Result<(), Error> {
        if (MIN_MS..=MAX_MS).contains(&self.unix_ms) {
            Ok(())
        } else {
            Err(Error::validate(record, field))
        }
    }
}

impl ValidateShape for Timestamp {
    fn validate_shape(&self) -> Result<(), Error> {
        self.validate_in("node", "timestamp")
    }
}

/// Provider clock value, kept as the original string plus an optional parse.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProviderTimestamp {
    pub original_string: String,
    pub parsed_unix_ms: Option<i64>,
}

impl ProviderTimestamp {
    pub const MAX_ORIGINAL_LEN: usize = 64;

    /// Keeps the provider string and stores a parsed instant when it is RFC 3339.
    #[must_use]
    pub fn from_provider_string(s: String) -> Self {
        let parsed_unix_ms = OffsetDateTime::parse(&s, &Rfc3339).ok().and_then(|dt| {
            let ms = dt.unix_timestamp_nanos() / 1_000_000;
            i64::try_from(ms).ok()
        });
        Self { original_string: s, parsed_unix_ms }
    }

    /// Rejects original strings longer than [`Self::MAX_ORIGINAL_LEN`].
    pub fn validate_in(&self, record: &'static str, field: &'static str) -> Result<(), Error> {
        if self.original_string.len() > Self::MAX_ORIGINAL_LEN {
            return Err(Error::validate(record, field));
        }
        Ok(())
    }
}

impl ValidateShape for ProviderTimestamp {
    fn validate_shape(&self) -> Result<(), Error> {
        self.validate_in("part", "provider_modified_at")
    }
}

impl PartialOrd for ProviderTimestamp {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ProviderTimestamp {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.parsed_unix_ms, other.parsed_unix_ms) {
            (Some(a), Some(b)) => a.cmp(&b),
            _ => self.original_string.cmp(&other.original_string),
        }
    }
}

//! Scalar newtypes (specs/unifs-types.md §5.2).

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::validate::ValidateShape;

/// Vault log revision (distinct from envelope revision).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VaultRevision(pub u64);

/// Envelope object revision sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EnvelopeRevision(pub u64);

impl PartialOrd for VaultRevision {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for VaultRevision {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.cmp(&other.0)
    }
}

impl PartialOrd for EnvelopeRevision {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for EnvelopeRevision {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.cmp(&other.0)
    }
}

/// Vault format version. First release accepts only `1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VaultFormatVersion(pub u16);

/// Content-encryption key generation. Zero is disallowed on live records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyVersion(pub u32);

/// Zero-based part index within a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PartIndex(pub u32);

impl KeyVersion {
    /// Reports `types.validate.<record>.<field>` when the version is zero.
    pub fn validate_in(&self, record: &'static str, field: &'static str) -> Result<(), Error> {
        if self.0 == 0 {
            return Err(Error::validate(record, field));
        }
        Ok(())
    }
}

impl ValidateShape for KeyVersion {
    fn validate_shape(&self) -> Result<(), Error> {
        self.validate_in("node", "key_version")
    }
}

impl VaultFormatVersion {
    /// Reports `types.validate.<record>.<field>` unless the value is `1`.
    pub fn validate_in(&self, record: &'static str, field: &'static str) -> Result<(), Error> {
        if self.0 != 1 {
            return Err(Error::validate(record, field));
        }
        Ok(())
    }
}

impl ValidateShape for VaultFormatVersion {
    fn validate_shape(&self) -> Result<(), Error> {
        self.validate_in("storage_config", "vault_format_version")
    }
}

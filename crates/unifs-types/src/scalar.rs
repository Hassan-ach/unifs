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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VaultFormatVersion(pub u16);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyVersion(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PartIndex(pub u32);

impl ValidateShape for KeyVersion {
    fn validate_shape(&self) -> Result<(), Error> {
        if self.0 == 0 {
            return Err(Error::validate("node", "key_version"));
        }
        Ok(())
    }
}

impl ValidateShape for VaultFormatVersion {
    fn validate_shape(&self) -> Result<(), Error> {
        if self.0 != 1 {
            return Err(Error::validate("storage_config", "vault_format_version"));
        }
        Ok(())
    }
}

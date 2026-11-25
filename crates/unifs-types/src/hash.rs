//! Integrity hash value types (specs/unifs-types.md §5.3).

use serde::{Deserialize, Serialize};

use crate::enums::ProviderChecksumAlg;
use crate::error::Error;
use crate::validate::ValidateShape;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProviderHash {
    pub algorithm: ProviderChecksumAlg,
    #[serde(with = "crate::serde_byte_vec::digest")]
    pub digest: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AppHash {
    #[serde(with = "crate::serde_byte_vec::digest")]
    pub digest: Vec<u8>,
}

impl ValidateShape for ProviderHash {
    fn validate_shape(&self) -> Result<(), Error> {
        match self.algorithm {
            ProviderChecksumAlg::Md5 if self.digest.len() == 16 => Ok(()),
            ProviderChecksumAlg::Md5 => Err(Error::validate("part", "provider_hash")),
        }
    }
}

impl ValidateShape for AppHash {
    fn validate_shape(&self) -> Result<(), Error> {
        if self.digest.len() == 32 {
            Ok(())
        } else {
            Err(Error::validate("part", "app_hash"))
        }
    }
}

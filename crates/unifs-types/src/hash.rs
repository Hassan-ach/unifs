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

impl ProviderHash {
    pub fn validate_in(&self, record: &'static str) -> Result<(), Error> {
        match self.algorithm {
            ProviderChecksumAlg::Md5 if self.digest.len() == 16 => Ok(()),
            ProviderChecksumAlg::Md5 => Err(Error::validate(record, "provider_hash")),
        }
    }
}

impl ValidateShape for ProviderHash {
    fn validate_shape(&self) -> Result<(), Error> {
        self.validate_in("part")
    }
}

impl AppHash {
    pub fn validate_in(&self, record: &'static str) -> Result<(), Error> {
        if self.digest.len() == 32 {
            Ok(())
        } else {
            Err(Error::validate(record, "app_hash"))
        }
    }
}

impl ValidateShape for AppHash {
    fn validate_shape(&self) -> Result<(), Error> {
        self.validate_in("part")
    }
}

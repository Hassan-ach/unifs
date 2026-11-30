use serde::{Deserialize, Serialize};

use crate::enums::PartStatus;
use crate::error::Error;
use crate::hash::{AppHash, ProviderHash};
use crate::id::{AccountId, CloudObjectName, FileId, ProviderObjectId};
use crate::scalar::PartIndex;
use crate::time::ProviderTimestamp;
use crate::validate::ValidateShape;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartRecord {
    pub file_id: FileId,
    pub part_index: PartIndex,
    pub byte_offset: u64,
    pub byte_length: u64,
    pub account_id: AccountId,
    pub provider_object_id: ProviderObjectId,
    pub cloud_object_name: CloudObjectName,
    pub provider_hash: Option<ProviderHash>,
    pub app_hash: Option<AppHash>,
    pub provider_modified_at: ProviderTimestamp,
    pub status: PartStatus,
}

impl ValidateShape for PartRecord {
    fn validate_shape(&self) -> Result<(), Error> {
        if self.byte_length == 0 {
            return Err(Error::validate("part", "byte_length"));
        }
        if self.provider_object_id.as_str().len() > ProviderObjectId::MAX_LEN {
            return Err(Error::validate("part", "provider_object_id"));
        }
        self.provider_modified_at.validate_in("part", "provider_modified_at")?;
        if let Some(ref h) = self.provider_hash {
            h.validate_in("part")?;
        }
        if let Some(ref h) = self.app_hash {
            h.validate_in("part")?;
        }
        Ok(())
    }
}

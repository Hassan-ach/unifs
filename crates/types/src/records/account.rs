use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::DISPLAY_IDENTIFIER_MAX_BYTES;
use crate::enums::{AccountRole, AccountStatus, ProviderId};
use crate::error::Error;
use crate::id::AccountId;
use crate::text::require_nfc;
use crate::validate::ValidateShape;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRecord {
    pub account_id: AccountId,
    pub provider: ProviderId,
    pub display_identifier: String,
    pub status: AccountStatus,
    pub role: AccountRole,
    pub total_capacity_bytes: Option<u64>,
    pub used_capacity_bytes: Option<u64>,
    pub provider_references: HashMap<String, String>,
}

impl fmt::Debug for AccountRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountRecord")
            .field("account_id", &self.account_id)
            .field("provider", &self.provider)
            .field("display_identifier", &"display_identifier:[redacted]")
            .field("status", &self.status)
            .field("role", &self.role)
            .field("total_capacity_bytes", &self.total_capacity_bytes)
            .field("used_capacity_bytes", &self.used_capacity_bytes)
            .field("provider_references", &self.provider_references.len())
            .finish()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRecordPatch {
    pub display_identifier: Option<String>,
    pub status: Option<AccountStatus>,
    pub role: Option<AccountRole>,
    pub total_capacity_bytes: Option<Option<u64>>,
    pub used_capacity_bytes: Option<Option<u64>>,
    pub provider_references: Option<HashMap<String, String>>,
}

impl AccountRecordPatch {
    #[must_use]
    pub fn has_change(&self) -> bool {
        self.display_identifier.is_some()
            || self.status.is_some()
            || self.role.is_some()
            || self.total_capacity_bytes.is_some()
            || self.used_capacity_bytes.is_some()
            || self.provider_references.is_some()
    }
}

fn validate_provider_references(map: &HashMap<String, String>) -> Result<(), Error> {
    if map.len() > 16 {
        return Err(Error::validate("account", "provider_references"));
    }
    for (k, v) in map {
        if k.len() > 64 || v.len() > 256 {
            return Err(Error::validate("account", "provider_references"));
        }
    }
    Ok(())
}

fn validate_display_identifier(s: &str) -> Result<(), Error> {
    if s.is_empty() || s.len() > DISPLAY_IDENTIFIER_MAX_BYTES {
        return Err(Error::validate("account", "display_identifier"));
    }
    require_nfc(s, "account", "display_identifier")
}

impl ValidateShape for AccountRecordPatch {
    fn validate_shape(&self) -> Result<(), Error> {
        if let Some(ref s) = self.display_identifier {
            validate_display_identifier(s)?;
        }
        if let Some(ref refs) = self.provider_references {
            validate_provider_references(refs)?;
        }
        Ok(())
    }
}

impl ValidateShape for AccountRecord {
    fn validate_shape(&self) -> Result<(), Error> {
        validate_display_identifier(&self.display_identifier)?;
        validate_provider_references(&self.provider_references)?;
        Ok(())
    }
}

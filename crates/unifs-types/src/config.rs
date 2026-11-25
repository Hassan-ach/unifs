//! Vault-replicated storage configuration (specs/unifs-types.md §5.4).

use serde::{Deserialize, Serialize};

use crate::enums::EncryptionMode;
use crate::error::Error;
use crate::scalar::VaultFormatVersion;
use crate::validate::ValidateShape;

pub const DEFAULT_SEGMENT_SIZE_BYTES: u32 = 1_048_576;

/// Vault-replicated storage settings (spec §5.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageConfig {
    pub vault_format_version: VaultFormatVersion,
    pub encryption_default: EncryptionMode,
    pub container_segment_size_bytes: u32,
}

impl StorageConfig {
    /// Storage settings for a newly created vault.
    #[must_use]
    pub fn new_vault_default(encryption_default: EncryptionMode) -> Self {
        Self {
            vault_format_version: VaultFormatVersion(1),
            encryption_default,
            container_segment_size_bytes: DEFAULT_SEGMENT_SIZE_BYTES,
        }
    }
}

/// Partial update of [`StorageConfig`]. An empty patch is rejected on `ConfigChanged`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageConfigPatch {
    pub vault_format_version: Option<VaultFormatVersion>,
    pub encryption_default: Option<EncryptionMode>,
    pub container_segment_size_bytes: Option<u32>,
}

impl StorageConfigPatch {
    /// True when the patch sets no storage field.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.vault_format_version.is_none()
            && self.encryption_default.is_none()
            && self.container_segment_size_bytes.is_none()
    }
}

impl ValidateShape for StorageConfig {
    fn validate_shape(&self) -> Result<(), Error> {
        self.vault_format_version.validate_shape()?;
        if self.container_segment_size_bytes == 0 || self.container_segment_size_bytes > 16_777_216
        {
            return Err(Error::validate("storage_config", "container_segment_size_bytes"));
        }
        Ok(())
    }
}

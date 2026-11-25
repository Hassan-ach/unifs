//! Vault record shapes (specs/unifs-types.md §5.5–5.9).

use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::config::StorageConfig;
use crate::enums::{
    AccountRole, AccountStatus, EncryptionMode, NodeKind, NodeStatus, PartStatus,
    PendingVaultOpKind, ProviderId,
};
use crate::error::Error;
use crate::hash::{AppHash, ProviderHash};
use crate::id::PendingOpId;
use crate::id::{AccountId, CloudObjectName, DeviceId, FileId, NodeId, ProviderObjectId, VaultId};
use crate::scalar::{KeyVersion, PartIndex, VaultFormatVersion, VaultRevision};
use crate::serde_uuid;
use crate::time::{ProviderTimestamp, Timestamp};
use crate::validate::ValidateShape;

pub const THUMBNAIL_MAX_BYTES: usize = 8192;
pub const NAME_MAX_SCALARS: usize = 255;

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
    pub fn has_change(&self) -> bool {
        self.display_identifier.is_some()
            || self.status.is_some()
            || self.role.is_some()
            || self.total_capacity_bytes.is_some()
            || self.used_capacity_bytes.is_some()
            || self.provider_references.is_some()
    }
}

impl ValidateShape for AccountRecord {
    fn validate_shape(&self) -> Result<(), Error> {
        if self.display_identifier.is_empty() || self.display_identifier.len() > 320 {
            return Err(Error::validate("account", "display_identifier"));
        }
        if self.provider_references.len() > 16 {
            return Err(Error::validate("account", "provider_references"));
        }
        for (k, v) in &self.provider_references {
            if k.len() > 64 || v.len() > 256 {
                return Err(Error::validate("account", "provider_references"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaMetadata {
    pub width_pixels: Option<u32>,
    pub height_pixels: Option<u32>,
    pub duration_ms: Option<u64>,
}

impl ValidateShape for MediaMetadata {
    fn validate_shape(&self) -> Result<(), Error> {
        Ok(())
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeRecord {
    pub node_id: NodeId,
    pub parent_id: Option<NodeId>,
    pub kind: NodeKind,
    pub name: String,
    pub created_at: Timestamp,
    pub modified_at: Timestamp,
    pub mime_type: Option<String>,
    pub size_bytes: Option<u64>,
    pub stored_size_bytes: Option<u64>,
    pub encryption_mode: EncryptionMode,
    pub key_version: KeyVersion,
    pub provider_hash: Option<ProviderHash>,
    pub app_hash: Option<AppHash>,
    pub status: NodeStatus,
    pub media_metadata: Option<MediaMetadata>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::serde_byte_vec::option"
    )]
    pub inline_thumbnail: Option<Vec<u8>>,
}

impl fmt::Debug for NodeRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let thumb = self
            .inline_thumbnail
            .as_ref()
            .map(|b| format!("[{} bytes]", b.len()))
            .unwrap_or_else(|| "None".to_owned());
        f.debug_struct("NodeRecord")
            .field("node_id", &self.node_id)
            .field("parent_id", &self.parent_id)
            .field("kind", &self.kind)
            .field("name", &self.name)
            .field("status", &self.status)
            .field("inline_thumbnail", &thumb)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeRecordPatch {
    pub name: Option<String>,
    pub modified_at: Option<Timestamp>,
    pub mime_type: Option<Option<String>>,
    pub size_bytes: Option<Option<u64>>,
    pub stored_size_bytes: Option<Option<u64>>,
    pub encryption_mode: Option<EncryptionMode>,
    pub key_version: Option<KeyVersion>,
    pub provider_hash: Option<Option<ProviderHash>>,
    pub app_hash: Option<Option<AppHash>>,
    pub status: Option<NodeStatus>,
    pub media_metadata: Option<Option<MediaMetadata>>,
    pub inline_thumbnail: Option<Option<Vec<u8>>>,
}

impl NodeRecordPatch {
    pub fn has_change(&self) -> bool {
        self.name.is_some()
            || self.modified_at.is_some()
            || self.mime_type.is_some()
            || self.size_bytes.is_some()
            || self.stored_size_bytes.is_some()
            || self.encryption_mode.is_some()
            || self.key_version.is_some()
            || self.provider_hash.is_some()
            || self.app_hash.is_some()
            || self.status.is_some()
            || self.media_metadata.is_some()
            || self.inline_thumbnail.is_some()
    }
}

fn validate_node_name(name: &str) -> Result<(), Error> {
    if name == "." || name == ".." {
        return Err(Error::validate("node", "name"));
    }
    let scalar_count = name.chars().count();
    if scalar_count == 0 || scalar_count > NAME_MAX_SCALARS {
        return Err(Error::validate("node", "name"));
    }
    Ok(())
}

impl ValidateShape for NodeRecord {
    fn validate_shape(&self) -> Result<(), Error> {
        validate_node_name(&self.name)?;
        self.created_at.validate_shape()?;
        self.modified_at.validate_shape()?;
        if self.modified_at.unix_ms < self.created_at.unix_ms {
            return Err(Error::validate("node", "modified_at"));
        }
        match self.kind {
            NodeKind::File => {
                if self.mime_type.is_none() {
                    return Err(Error::validate("node", "mime_type"));
                }
                self.key_version.validate_shape()?;
                if matches!(self.status, NodeStatus::Complete | NodeStatus::Flagged)
                    && self.stored_size_bytes.is_none()
                {
                    return Err(Error::validate("node", "stored_size_bytes"));
                }
            }
            NodeKind::Folder => {
                if !matches!(self.status, NodeStatus::Complete) {
                    return Err(Error::validate("node", "status"));
                }
            }
        }
        if let Some(ref h) = self.provider_hash {
            h.validate_shape()?;
        }
        if let Some(ref h) = self.app_hash {
            h.validate_shape()?;
        }
        if let Some(ref media) = self.media_metadata {
            media.validate_shape()?;
        }
        if let Some(ref thumb) = self.inline_thumbnail {
            if thumb.len() > THUMBNAIL_MAX_BYTES {
                return Err(Error::validate("node", "inline_thumbnail"));
            }
        }
        Ok(())
    }
}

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
        self.provider_modified_at.validate_shape()?;
        if let Some(ref h) = self.provider_hash {
            h.validate_shape()?;
        }
        if let Some(ref h) = self.app_hash {
            h.validate_shape()?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingVaultOpSummary {
    #[serde(with = "serde_uuid")]
    pub op_id: PendingOpId,
    pub kind: PendingVaultOpKind,
    pub started_by_device: DeviceId,
    pub started_at: Timestamp,
    pub subject_account_id: Option<AccountId>,
    pub note: Option<String>,
}

impl ValidateShape for PendingVaultOpSummary {
    fn validate_shape(&self) -> Result<(), Error> {
        self.started_at.validate_shape()?;
        if let Some(ref note) = self.note {
            if note.len() > 128 {
                return Err(Error::validate("pending", "note"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotPayload {
    pub vault_id: VaultId,
    pub format_version: VaultFormatVersion,
    pub revision: VaultRevision,
    pub vault_key_version: KeyVersion,
    pub created_at: Timestamp,
    pub accounts: Vec<AccountRecord>,
    pub nodes: Vec<NodeRecord>,
    pub parts: Vec<PartRecord>,
    pub storage_config: StorageConfig,
    pub pending_ops: Vec<PendingVaultOpSummary>,
}

impl ValidateShape for SnapshotPayload {
    fn validate_shape(&self) -> Result<(), Error> {
        self.format_version.validate_shape()?;
        self.vault_key_version.validate_shape()?;
        self.created_at.validate_shape()?;
        self.storage_config.validate_shape()?;

        let mut masters = 0u32;
        let mut seen_accounts = std::collections::HashSet::new();
        for a in &self.accounts {
            a.validate_shape()?;
            if !seen_accounts.insert(a.account_id) {
                return Err(Error::validate("snapshot", "accounts"));
            }
            if a.role == AccountRole::Master {
                masters += 1;
            }
        }
        if masters != 1 {
            return Err(Error::validate("snapshot", "accounts"));
        }

        let mut roots = 0u32;
        let mut seen_nodes = std::collections::HashSet::new();
        for n in &self.nodes {
            n.validate_shape()?;
            if !seen_nodes.insert(n.node_id) {
                return Err(Error::validate("snapshot", "nodes"));
            }
            if n.parent_id.is_none() {
                roots += 1;
                if n.kind != NodeKind::Folder {
                    return Err(Error::validate("snapshot", "nodes"));
                }
            }
        }
        if roots != 1 {
            return Err(Error::validate("snapshot", "nodes"));
        }

        for p in &self.parts {
            p.validate_shape()?;
        }

        for po in &self.pending_ops {
            po.validate_shape()?;
        }

        Ok(())
    }
}

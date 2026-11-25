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
use crate::text::require_nfc;
use crate::time::{ProviderTimestamp, Timestamp};
use crate::validate::ValidateShape;

pub const THUMBNAIL_MAX_BYTES: usize = crate::serde_byte_vec::THUMBNAIL_DECODE_MAX;
pub const NAME_MAX_SCALARS: usize = 255;

/// Connected storage account row (spec §5.5).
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

/// Partial update of an [`AccountRecord`]. At least one field must be set.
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
    /// True when the patch sets at least one account field.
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
    if s.is_empty() || s.len() > 320 {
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

/// Optional image or media dimensions stored on a node.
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

/// File or folder row (spec §5.6).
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

/// Partial update of a [`NodeRecord`]. At least one field must be set.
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
    /// True when the patch sets at least one node field.
    #[must_use]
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
    require_nfc(name, "node", "name")
}

impl ValidateShape for NodeRecordPatch {
    fn validate_shape(&self) -> Result<(), Error> {
        if let Some(ref name) = self.name {
            validate_node_name(name)?;
        }
        if let Some(ref modified) = self.modified_at {
            modified.validate_in("node", "modified_at")?;
        }
        if let Some(Some(ref mime)) = self.mime_type {
            if mime.is_empty() || mime.len() > 255 {
                return Err(Error::validate("node", "mime_type"));
            }
            require_nfc(mime, "node", "mime_type")?;
        }
        if let Some(ref inner) = self.key_version {
            inner.validate_in("node", "key_version")?;
        }
        if let Some(Some(ref h)) = self.provider_hash {
            h.validate_in("node")?;
        }
        if let Some(Some(ref h)) = self.app_hash {
            h.validate_in("node")?;
        }
        if let Some(Some(ref media)) = self.media_metadata {
            media.validate_shape()?;
        }
        if let Some(Some(ref bytes)) = self.inline_thumbnail {
            if bytes.len() > THUMBNAIL_MAX_BYTES {
                return Err(Error::validate("node", "inline_thumbnail"));
            }
        }
        Ok(())
    }
}

fn validate_node_kind(node: &NodeRecord) -> Result<(), Error> {
    match node.kind {
        NodeKind::File => {
            if let Some(ref mime) = node.mime_type {
                if mime.is_empty() || mime.len() > 255 {
                    return Err(Error::validate("node", "mime_type"));
                }
                require_nfc(mime, "node", "mime_type")?;
            } else {
                return Err(Error::validate("node", "mime_type"));
            }
            node.key_version.validate_in("node", "key_version")?;
            if matches!(node.status, NodeStatus::Complete | NodeStatus::Flagged)
                && node.stored_size_bytes.is_none()
            {
                return Err(Error::validate("node", "stored_size_bytes"));
            }
        }
        NodeKind::Folder => {
            if node.mime_type.is_some() {
                return Err(Error::validate("node", "mime_type"));
            }
            if !matches!(node.status, NodeStatus::Complete) {
                return Err(Error::validate("node", "status"));
            }
        }
    }
    Ok(())
}

impl ValidateShape for NodeRecord {
    fn validate_shape(&self) -> Result<(), Error> {
        validate_node_name(&self.name)?;
        self.created_at.validate_in("node", "created_at")?;
        self.modified_at.validate_in("node", "modified_at")?;
        if self.modified_at.unix_ms < self.created_at.unix_ms {
            return Err(Error::validate("node", "modified_at"));
        }
        validate_node_kind(self)?;
        if let Some(ref h) = self.provider_hash {
            h.validate_in("node")?;
        }
        if let Some(ref h) = self.app_hash {
            h.validate_in("node")?;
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

/// One byte range of a file stored on a provider (spec §5.8).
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

/// In-progress vault operation recorded in the snapshot (spec §5.9).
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
        self.started_at.validate_in("pending", "started_at")?;
        if let Some(ref note) = self.note {
            if note.len() > 128 {
                return Err(Error::validate("pending", "note"));
            }
        }
        Ok(())
    }
}

/// Full vault snapshot body (spec §5.10).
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

fn validate_snapshot_accounts(accounts: &[AccountRecord]) -> Result<(), Error> {
    let mut masters = 0u32;
    let mut seen_accounts = std::collections::HashSet::new();
    for account in accounts {
        account.validate_shape()?;
        if !seen_accounts.insert(account.account_id) {
            return Err(Error::validate("snapshot", "accounts"));
        }
        if account.role == AccountRole::Master {
            masters += 1;
        }
    }
    if masters != 1 {
        return Err(Error::validate("snapshot", "accounts"));
    }
    Ok(())
}

fn validate_snapshot_nodes(nodes: &[NodeRecord]) -> Result<(), Error> {
    let mut roots = 0u32;
    let mut seen_nodes = std::collections::HashSet::new();
    for node in nodes {
        node.validate_shape()?;
        if !seen_nodes.insert(node.node_id) {
            return Err(Error::validate("snapshot", "nodes"));
        }
        if node.parent_id.is_none() {
            roots += 1;
            if node.kind != NodeKind::Folder {
                return Err(Error::validate("snapshot", "nodes"));
            }
        }
    }
    if roots != 1 {
        return Err(Error::validate("snapshot", "nodes"));
    }
    Ok(())
}

fn validate_snapshot_pending(pending_ops: &[PendingVaultOpSummary]) -> Result<(), Error> {
    let mut seen_pending = std::collections::HashSet::new();
    for pending in pending_ops {
        pending.validate_shape()?;
        if !seen_pending.insert(pending.op_id) {
            return Err(Error::validate("snapshot", "pending_ops"));
        }
    }
    Ok(())
}

impl ValidateShape for SnapshotPayload {
    fn validate_shape(&self) -> Result<(), Error> {
        self.format_version.validate_in("snapshot", "format_version")?;
        self.vault_key_version.validate_in("snapshot", "vault_key_version")?;
        self.created_at.validate_in("snapshot", "created_at")?;
        self.storage_config.validate_shape()?;
        validate_snapshot_accounts(&self.accounts)?;
        validate_snapshot_nodes(&self.nodes)?;
        for part in &self.parts {
            part.validate_shape()?;
        }
        validate_snapshot_pending(&self.pending_ops)
    }
}

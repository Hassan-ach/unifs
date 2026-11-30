use std::fmt;

use serde::{Deserialize, Serialize};

use crate::enums::{EncryptionMode, NodeKind, NodeStatus};
use crate::error::Error;
use crate::hash::{AppHash, ProviderHash};
use crate::id::NodeId;
use crate::scalar::KeyVersion;
use crate::text::require_nfc;
use crate::time::Timestamp;
use crate::validate::ValidateShape;

use super::{NAME_MAX_SCALARS, THUMBNAIL_MAX_BYTES};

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
    if name == "."
        || name == ".."
        || name.chars().any(|character| {
            character == '/' || character == '\\' || character == '\0' || character.is_control()
        })
    {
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

use unifs_types::{NodeId, NodeKind, NodeRecord, NodeStatus, ValidateShape, VaultOp};

use crate::error::Error;
use crate::name::{validate_created_at, validate_modified_at, validate_node_name};
use crate::request::{NewFile, NewFolder};
use crate::result::CreatedNode;
use crate::tree::Tree;

impl Tree {
    #[must_use = "a create error must be handled"]
    pub fn create_folder(&self, request: NewFolder) -> Result<CreatedNode, Error> {
        self.check_create_target(request.parent_id, request.node_id, &request.name)?;
        validate_created_at(request.created_at)?;
        validate_modified_at(request.modified_at, request.created_at)?;

        let record = NodeRecord {
            node_id: request.node_id,
            parent_id: Some(request.parent_id),
            kind: NodeKind::Folder,
            name: request.name,
            created_at: request.created_at,
            modified_at: request.modified_at,
            mime_type: None,
            size_bytes: None,
            stored_size_bytes: None,
            encryption_mode: request.encryption_mode,
            key_version: request.key_version,
            provider_hash: None,
            app_hash: None,
            status: NodeStatus::Complete,
            media_metadata: None,
            inline_thumbnail: None,
        };
        record.validate_shape().map_err(|_| Error::InvalidNode)?;

        Ok(CreatedNode { node_id: record.node_id, ops: vec![VaultOp::NodeCreated { record }] })
    }

    #[must_use = "a create error must be handled"]
    pub fn create_file(&self, request: NewFile) -> Result<CreatedNode, Error> {
        self.check_create_target(request.parent_id, request.node_id, &request.name)?;
        validate_created_at(request.created_at)?;
        validate_modified_at(request.modified_at, request.created_at)?;
        if request.status == NodeStatus::Deleting {
            return Err(Error::InvalidNode);
        }

        let record = NodeRecord {
            node_id: request.node_id,
            parent_id: Some(request.parent_id),
            kind: NodeKind::File,
            name: request.name,
            created_at: request.created_at,
            modified_at: request.modified_at,
            mime_type: Some(request.mime_type),
            size_bytes: request.size_bytes,
            stored_size_bytes: request.stored_size_bytes,
            encryption_mode: request.encryption_mode,
            key_version: request.key_version,
            provider_hash: request.provider_hash,
            app_hash: request.app_hash,
            status: request.status,
            media_metadata: request.media_metadata,
            inline_thumbnail: None,
        };
        record.validate_shape().map_err(|_| Error::InvalidNode)?;

        Ok(CreatedNode { node_id: record.node_id, ops: vec![VaultOp::NodeCreated { record }] })
    }

    fn check_create_target(
        &self,
        parent_id: NodeId,
        node_id: NodeId,
        name: &str,
    ) -> Result<(), Error> {
        let parent = self.nodes.get(&parent_id).ok_or(Error::NodeNotFound)?;
        if parent.kind != NodeKind::Folder {
            return Err(Error::ParentNotFolder);
        }
        if self.nodes.contains_key(&node_id) {
            return Err(Error::NodeExists);
        }
        validate_node_name(name)?;
        if self.sibling_holds_name(parent_id, name) {
            return Err(Error::DuplicateName);
        }
        Ok(())
    }
}

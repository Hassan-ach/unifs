use unifs_types::{
    NodeId, NodeKind, NodeRecord, NodeRecordPatch, NodeStatus, ValidateShape, VaultOp,
};

use crate::error::Error;
use crate::name::{validate_created_at, validate_modified_at, validate_node_name};
use crate::request::{MoveRequest, NewFile, NewFolder, RenameRequest};
use crate::result::{CreatedNode, DeletedSubtree, MovedNode, RenamedNode};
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

    #[must_use = "a rename error must be handled"]
    pub fn rename(&self, request: RenameRequest) -> Result<RenamedNode, Error> {
        let node = self.nodes.get(&request.node_id).ok_or(Error::NodeNotFound)?;
        if request.node_id == self.root {
            return Err(Error::RootProtected);
        }
        validate_node_name(&request.new_name)?;

        let old_name = node.name.clone();
        if request.new_name == old_name {
            return Ok(RenamedNode {
                node_id: request.node_id,
                old_name,
                new_name: request.new_name,
                ops: Vec::new(),
            });
        }

        let parent_id = node.parent_id.ok_or(Error::MissingParent)?;
        if self.sibling_holds_name(parent_id, &request.new_name) {
            return Err(Error::DuplicateName);
        }
        validate_modified_at(request.modified_at, node.created_at)?;

        let patch = NodeRecordPatch {
            name: Some(request.new_name.clone()),
            modified_at: Some(request.modified_at),
            ..NodeRecordPatch::default()
        };

        Ok(RenamedNode {
            node_id: request.node_id,
            old_name,
            new_name: request.new_name,
            ops: vec![VaultOp::NodeUpdated { node_id: request.node_id, patch }],
        })
    }

    #[must_use = "a move error must be handled"]
    pub fn move_node(&self, request: MoveRequest) -> Result<MovedNode, Error> {
        let node = self.nodes.get(&request.node_id).ok_or(Error::NodeNotFound)?;
        if request.node_id == self.root {
            return Err(Error::RootProtected);
        }
        let new_parent = self.nodes.get(&request.new_parent_id).ok_or(Error::NodeNotFound)?;
        if new_parent.kind != NodeKind::Folder {
            return Err(Error::ParentNotFolder);
        }
        if request.new_parent_id == request.node_id {
            return Err(Error::MoveIntoSelf);
        }
        if self.is_in_subtree(request.node_id, request.new_parent_id) {
            return Err(Error::MoveIntoDescendant);
        }

        let old_parent_id = node.parent_id.ok_or(Error::MissingParent)?;
        if old_parent_id == request.new_parent_id {
            return Ok(MovedNode {
                node_id: request.node_id,
                old_parent_id,
                new_parent_id: request.new_parent_id,
                ops: Vec::new(),
            });
        }
        if self.sibling_holds_name(request.new_parent_id, &node.name) {
            return Err(Error::DuplicateName);
        }
        validate_modified_at(request.modified_at, node.created_at)?;

        let patch = NodeRecordPatch {
            modified_at: Some(request.modified_at),
            ..NodeRecordPatch::default()
        };

        Ok(MovedNode {
            node_id: request.node_id,
            old_parent_id,
            new_parent_id: request.new_parent_id,
            ops: vec![
                VaultOp::NodeMoved {
                    node_id: request.node_id,
                    new_parent_id: request.new_parent_id,
                },
                VaultOp::NodeUpdated { node_id: request.node_id, patch },
            ],
        })
    }

    #[must_use = "a delete error must be handled"]
    pub fn delete_subtree(&self, node_id: NodeId) -> Result<DeletedSubtree, Error> {
        if !self.nodes.contains_key(&node_id) {
            return Err(Error::NodeNotFound);
        }
        if node_id == self.root {
            return Err(Error::RootProtected);
        }

        let mut deleted = Vec::new();
        let mut stack = vec![(node_id, false)];
        while let Some((id, expanded)) = stack.pop() {
            if expanded {
                deleted.push(id);
                continue;
            }
            stack.push((id, true));
            if let Some(children) = self.child_names.get(&id) {
                for child in children.values().rev() {
                    stack.push((*child, false));
                }
            }
        }

        let ops = deleted.iter().map(|id| VaultOp::NodeDeleted { node_id: *id }).collect();

        Ok(DeletedSubtree { root_id: node_id, deleted, ops })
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

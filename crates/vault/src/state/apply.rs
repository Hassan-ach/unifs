use std::collections::BTreeSet;

use types::{AccountId, AccountRole, ChangeRecordHeader, NodeId, NodeKind, ValidateShape, VaultOp};

use crate::error::Error;

use super::{accept_format_version, rotation_from_pending, VaultState};

impl VaultState {
    pub fn apply_change_record(mut self, record: &ChangeRecordHeader) -> Result<Self, Error> {
        record.validate_shape()?;
        if record.vault_id != self.vault_id {
            return Err(Error::vault_id());
        }
        let expected = self.revision.0.checked_add(1).ok_or_else(Error::revision_overflow)?;
        if record.revision.0 != expected {
            return Err(Error::out_of_order());
        }
        if record.base_revision != self.revision {
            return Err(Error::base_mismatch());
        }

        let mut touched_nodes = BTreeSet::new();
        let mut touched_accounts = BTreeSet::new();
        for operation in &record.operations {
            self.apply_operation(operation, &mut touched_nodes, &mut touched_accounts)?;
        }
        self.revision = record.revision;
        self.finish_record(&touched_nodes, &touched_accounts)?;
        Ok(self)
    }

    fn apply_operation(
        &mut self,
        operation: &VaultOp,
        touched_nodes: &mut BTreeSet<NodeId>,
        touched_accounts: &mut BTreeSet<AccountId>,
    ) -> Result<(), Error> {
        match operation {
            VaultOp::AccountAdded { record } => {
                if self.accounts.contains_key(&record.account_id) {
                    return Err(Error::account_exists());
                }
                self.accounts.insert(record.account_id, record.clone());
                touched_accounts.insert(record.account_id);
                Ok(())
            }
            VaultOp::AccountUpdated { account_id, patch } => {
                let account =
                    self.accounts.get_mut(account_id).ok_or_else(Error::account_missing)?;
                if let Some(display_identifier) = &patch.display_identifier {
                    account.display_identifier = display_identifier.clone();
                }
                if let Some(status) = patch.status {
                    account.status = status;
                }
                if let Some(role) = patch.role {
                    account.role = role;
                }
                if let Some(total) = patch.total_capacity_bytes {
                    account.total_capacity_bytes = total;
                }
                if let Some(used) = patch.used_capacity_bytes {
                    account.used_capacity_bytes = used;
                }
                if let Some(references) = &patch.provider_references {
                    account.provider_references = references.clone();
                }
                touched_accounts.insert(*account_id);
                Ok(())
            }
            VaultOp::AccountRemoved { account_id } => {
                if !self.accounts.contains_key(account_id) {
                    return Err(Error::account_missing());
                }
                if self
                    .parts
                    .values()
                    .flatten()
                    .any(|part_record| part_record.account_id == *account_id)
                {
                    return Err(Error::account_in_use());
                }
                self.accounts.remove(account_id);
                Ok(())
            }
            VaultOp::NodeCreated { record } => {
                if self.nodes.contains_key(&record.node_id) {
                    return Err(Error::node_exists());
                }
                match record.parent_id {
                    Some(parent_id) => {
                        let parent =
                            self.nodes.get(&parent_id).ok_or_else(Error::parent_missing)?;
                        if parent.kind != NodeKind::Folder {
                            return Err(Error::parent_not_folder());
                        }
                        if self.sibling_name_exists(Some(parent_id), &record.name, record.node_id) {
                            return Err(Error::name_exists());
                        }
                    }
                    None => return Err(Error::root()),
                }
                self.nodes.insert(record.node_id, record.clone());
                touched_nodes.insert(record.node_id);
                Ok(())
            }
            VaultOp::NodeUpdated { node_id, patch } => {
                let existing = self.nodes.get(node_id).ok_or_else(Error::node_missing)?;
                if patch.encryption_mode.is_some_and(|mode| mode != existing.encryption_mode)
                    || patch.key_version.is_some_and(|version| version != existing.key_version)
                {
                    return Err(Error::node_identity());
                }
                if let Some(name) = &patch.name {
                    if self.sibling_name_exists(existing.parent_id, name, *node_id) {
                        return Err(Error::name_exists());
                    }
                }
                let node = self.nodes.get_mut(node_id).ok_or_else(Error::node_missing)?;
                if let Some(name) = &patch.name {
                    node.name = name.clone();
                }
                if let Some(modified_at) = patch.modified_at {
                    node.modified_at = modified_at;
                }
                if let Some(mime_type) = &patch.mime_type {
                    node.mime_type = mime_type.clone();
                }
                if let Some(size_bytes) = patch.size_bytes {
                    node.size_bytes = size_bytes;
                }
                if let Some(stored_size_bytes) = patch.stored_size_bytes {
                    node.stored_size_bytes = stored_size_bytes;
                }
                if let Some(provider_hash) = &patch.provider_hash {
                    node.provider_hash = provider_hash.clone();
                }
                if let Some(app_hash) = &patch.app_hash {
                    node.app_hash = app_hash.clone();
                }
                if let Some(status) = patch.status {
                    node.status = status;
                }
                if let Some(media_metadata) = &patch.media_metadata {
                    node.media_metadata = media_metadata.clone();
                }
                if let Some(inline_thumbnail) = &patch.inline_thumbnail {
                    node.inline_thumbnail = inline_thumbnail.clone();
                }
                touched_nodes.insert(*node_id);
                Ok(())
            }
            VaultOp::NodeMoved { node_id, new_parent_id } => {
                let node = self.nodes.get(node_id).ok_or_else(Error::node_missing)?;
                if *node_id == self.root {
                    return Err(Error::root());
                }
                if new_parent_id == node_id {
                    return Err(Error::cycle());
                }
                let parent = self.nodes.get(new_parent_id).ok_or_else(Error::parent_missing)?;
                if parent.kind != NodeKind::Folder {
                    return Err(Error::parent_not_folder());
                }
                let mut current = Some(*new_parent_id);
                while let Some(ancestor_id) = current {
                    if ancestor_id == *node_id {
                        return Err(Error::cycle());
                    }
                    let ancestor =
                        self.nodes.get(&ancestor_id).ok_or_else(Error::parent_missing)?;
                    current = ancestor.parent_id;
                }
                if self.sibling_name_exists(Some(*new_parent_id), &node.name, *node_id) {
                    return Err(Error::name_exists());
                }
                let node = self.nodes.get_mut(node_id).ok_or_else(Error::node_missing)?;
                node.parent_id = Some(*new_parent_id);
                touched_nodes.insert(*node_id);
                Ok(())
            }
            VaultOp::NodeDeleted { node_id } => {
                let node = self.nodes.get(node_id).ok_or_else(Error::node_missing)?;
                if *node_id == self.root {
                    return Err(Error::root());
                }
                if node.kind == NodeKind::Folder
                    && self.nodes.values().any(|candidate| candidate.parent_id == Some(*node_id))
                {
                    return Err(Error::folder_not_empty());
                }
                if node.kind == NodeKind::File {
                    self.parts.remove(node_id);
                }
                self.nodes.remove(node_id);
                Ok(())
            }
            VaultOp::ThumbnailSet { node_id, inline_thumbnail } => {
                let node = self.nodes.get_mut(node_id).ok_or_else(Error::node_missing)?;
                node.inline_thumbnail = inline_thumbnail.clone();
                touched_nodes.insert(*node_id);
                Ok(())
            }
            VaultOp::PartsSet { file_id, parts } => {
                let node = self.nodes.get(file_id).ok_or_else(Error::node_missing)?;
                if node.kind != NodeKind::File {
                    return Err(Error::not_a_file());
                }
                for (position, part_record) in parts.iter().enumerate() {
                    part_record.validate_shape()?;
                    if part_record.file_id != *file_id {
                        return Err(Error::part_file());
                    }
                    let expected = u32::try_from(position).map_err(|_| Error::part_index())?;
                    if part_record.part_index.0 != expected {
                        return Err(Error::part_index());
                    }
                    if !self.accounts.contains_key(&part_record.account_id) {
                        return Err(Error::account_missing());
                    }
                }
                if parts.is_empty() {
                    self.parts.remove(file_id);
                } else {
                    self.parts.insert(*file_id, parts.clone());
                }
                Ok(())
            }
            VaultOp::ConfigChanged { patch } => {
                if let Some(version) = patch.vault_format_version {
                    let accepted = accept_format_version(self.format_version, version)?;
                    self.storage_config.vault_format_version = accepted;
                    self.format_version = accepted;
                }
                if let Some(encryption_default) = patch.encryption_default {
                    self.storage_config.encryption_default = encryption_default;
                }
                if let Some(segment_size) = patch.container_segment_size_bytes {
                    self.storage_config.container_segment_size_bytes = segment_size;
                }
                Ok(())
            }
            VaultOp::PendingOpSet { summary } => {
                self.pending_ops.insert(summary.op_id, summary.clone());
                Ok(())
            }
            VaultOp::PendingOpCleared { op_id } => {
                if self.pending_ops.remove(op_id).is_none() {
                    return Err(Error::pending_missing());
                }
                Ok(())
            }
            VaultOp::RotationStarted { scope, device_id: _ } => {
                if self.open_rotation.is_some() {
                    return Err(Error::rotation_open());
                }
                self.open_rotation = Some(*scope);
                Ok(())
            }
            VaultOp::RotationFinished { scope } => {
                if self.open_rotation != Some(*scope) {
                    return Err(Error::rotation_not_open());
                }
                self.open_rotation = None;
                Ok(())
            }
        }
    }

    fn sibling_name_exists(&self, parent_id: Option<NodeId>, name: &str, node_id: NodeId) -> bool {
        self.nodes.values().any(|candidate| {
            candidate.node_id != node_id
                && candidate.parent_id == parent_id
                && candidate.name == name
        })
    }

    fn finish_record(
        &self,
        touched_nodes: &BTreeSet<NodeId>,
        touched_accounts: &BTreeSet<AccountId>,
    ) -> Result<(), Error> {
        for account_id in touched_accounts {
            if let Some(account) = self.accounts.get(account_id) {
                account.validate_shape()?;
            }
        }
        for node_id in touched_nodes {
            if let Some(node) = self.nodes.get(node_id) {
                node.validate_shape()?;
            }
        }
        if self.accounts.values().filter(|account| account.role == AccountRole::Master).count() != 1
        {
            return Err(Error::invariant());
        }
        let root = self.nodes.get(&self.root).ok_or_else(Error::invariant)?;
        if root.parent_id.is_some() || root.kind != NodeKind::Folder {
            return Err(Error::invariant());
        }
        if rotation_from_pending(&self.pending_ops) != self.open_rotation {
            return Err(Error::rotation_pending());
        }
        Ok(())
    }
}

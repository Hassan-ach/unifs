use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use uuid::Uuid;

use unifs_types::{
    AccountId, AccountRecord, AccountRole, ChangeRecordHeader, DeviceId, FileId, KeyVersion,
    NodeId, NodeKind, NodeRecord, PartRecord, PendingVaultOpKind, PendingVaultOpSummary,
    RotationScope, SnapshotPayload, StorageConfig, Timestamp, ValidateShape, VaultFormatVersion,
    VaultId, VaultOp, VaultRevision,
};

use crate::error::Error;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PendingOpsSummary {
    total: usize,
    migrations: usize,
    vault_key_rotations: usize,
    recovery_set_replacements: usize,
    master_account_moves: usize,
    other_device_pending: bool,
}

impl PendingOpsSummary {
    #[must_use]
    pub fn total(&self) -> usize {
        self.total
    }

    #[must_use]
    pub fn migrations(&self) -> usize {
        self.migrations
    }

    #[must_use]
    pub fn vault_key_rotations(&self) -> usize {
        self.vault_key_rotations
    }

    #[must_use]
    pub fn recovery_set_replacements(&self) -> usize {
        self.recovery_set_replacements
    }

    #[must_use]
    pub fn master_account_moves(&self) -> usize {
        self.master_account_moves
    }

    #[must_use]
    pub fn other_device_pending(&self) -> bool {
        self.other_device_pending
    }
}

#[derive(Clone)]
pub struct VaultState {
    vault_id: VaultId,
    format_version: VaultFormatVersion,
    revision: VaultRevision,
    vault_key_version: KeyVersion,
    accounts: BTreeMap<AccountId, AccountRecord>,
    nodes: BTreeMap<NodeId, NodeRecord>,
    parts: BTreeMap<NodeId, Vec<PartRecord>>,
    storage_config: StorageConfig,
    pending_ops: BTreeMap<Uuid, PendingVaultOpSummary>,
    root: NodeId,
    open_rotation: Option<RotationScope>,
}

impl VaultState {
    pub fn from_snapshot(snapshot: SnapshotPayload) -> Result<Self, Error> {
        snapshot.validate_shape()?;

        let mut accounts = BTreeMap::new();
        for account in snapshot.accounts {
            accounts.insert(account.account_id, account);
        }

        let mut nodes = BTreeMap::new();
        for node in snapshot.nodes {
            nodes.insert(node.node_id, node);
        }

        let root = single_root(&nodes)?;
        for node in nodes.values() {
            if let Some(parent_id) = node.parent_id {
                let parent = nodes.get(&parent_id).ok_or_else(Error::parent_missing)?;
                if parent.kind != NodeKind::Folder {
                    return Err(Error::parent_not_folder());
                }
            }
        }
        validate_tree(&nodes)?;

        let mut grouped: BTreeMap<NodeId, Vec<PartRecord>> = BTreeMap::new();
        for part_record in snapshot.parts {
            let node = nodes.get(&part_record.file_id).ok_or_else(Error::not_a_file)?;
            if node.kind != NodeKind::File {
                return Err(Error::not_a_file());
            }
            if !accounts.contains_key(&part_record.account_id) {
                return Err(Error::account_missing());
            }
            grouped.entry(part_record.file_id).or_default().push(part_record);
        }
        let mut parts = BTreeMap::new();
        for (file_id, mut file_parts) in grouped {
            file_parts.sort_by_key(|part_record| part_record.part_index.0);
            for (position, part_record) in file_parts.iter().enumerate() {
                let expected = u32::try_from(position).map_err(|_| Error::part_index())?;
                if part_record.file_id != file_id || part_record.part_index.0 != expected {
                    return Err(Error::part_index());
                }
            }
            parts.insert(file_id, file_parts);
        }

        let mut pending_ops = BTreeMap::new();
        for summary in snapshot.pending_ops {
            pending_ops.insert(summary.op_id, summary);
        }
        let open_rotation = rotation_from_pending(&pending_ops);

        Ok(Self {
            vault_id: snapshot.vault_id,
            format_version: snapshot.format_version,
            revision: snapshot.revision,
            vault_key_version: snapshot.vault_key_version,
            accounts,
            nodes,
            parts,
            storage_config: snapshot.storage_config,
            pending_ops,
            root,
            open_rotation,
        })
    }

    #[must_use]
    pub fn vault_id(&self) -> VaultId {
        self.vault_id
    }

    #[must_use]
    pub fn format_version(&self) -> VaultFormatVersion {
        self.format_version
    }

    #[must_use]
    pub fn revision(&self) -> VaultRevision {
        self.revision
    }

    #[must_use]
    pub fn vault_key_version(&self) -> KeyVersion {
        self.vault_key_version
    }

    #[must_use]
    pub fn root_id(&self) -> NodeId {
        self.root
    }

    #[must_use]
    pub fn accounts(&self) -> &BTreeMap<AccountId, AccountRecord> {
        &self.accounts
    }

    #[must_use]
    pub fn nodes(&self) -> &BTreeMap<NodeId, NodeRecord> {
        &self.nodes
    }

    #[must_use]
    pub fn parts(&self) -> &BTreeMap<NodeId, Vec<PartRecord>> {
        &self.parts
    }

    #[must_use]
    pub fn parts_for(&self, file_id: FileId) -> &[PartRecord] {
        self.parts.get(&file_id).map(Vec::as_slice).unwrap_or(&[])
    }

    #[must_use]
    pub fn storage_config(&self) -> &StorageConfig {
        &self.storage_config
    }

    #[must_use]
    pub fn pending_ops(&self) -> &BTreeMap<Uuid, PendingVaultOpSummary> {
        &self.pending_ops
    }

    #[must_use]
    pub fn open_rotation(&self) -> Option<RotationScope> {
        self.open_rotation
    }

    #[must_use]
    pub fn pending_summary(&self, device_id: DeviceId) -> PendingOpsSummary {
        let mut summary = PendingOpsSummary::default();
        for pending in self.pending_ops.values() {
            summary.total += 1;
            match pending.kind {
                PendingVaultOpKind::Migration => summary.migrations += 1,
                PendingVaultOpKind::VaultKeyRotation => summary.vault_key_rotations += 1,
                PendingVaultOpKind::RecoverySetReplacement => {
                    summary.recovery_set_replacements += 1;
                }
                PendingVaultOpKind::MasterAccountMove => summary.master_account_moves += 1,
            }
            if pending.started_by_device != device_id {
                summary.other_device_pending = true;
            }
        }
        summary
    }

    pub fn rotation_guard(&self, device_id: DeviceId) -> Result<(), Error> {
        if self.pending_ops.values().any(|pending| pending.started_by_device != device_id) {
            return Err(Error::rotation_blocked());
        }
        Ok(())
    }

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
                    }
                    None => return Err(Error::root()),
                }
                self.nodes.insert(record.node_id, record.clone());
                touched_nodes.insert(record.node_id);
                Ok(())
            }
            VaultOp::NodeUpdated { node_id, patch } => {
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
                if let Some(encryption_mode) = patch.encryption_mode {
                    node.encryption_mode = encryption_mode;
                }
                if let Some(key_version) = patch.key_version {
                    node.key_version = key_version;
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
                if !self.nodes.contains_key(node_id) {
                    return Err(Error::node_missing());
                }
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

    #[must_use]
    pub fn to_snapshot_payload(&self, created_at: Timestamp) -> SnapshotPayload {
        SnapshotPayload {
            vault_id: self.vault_id,
            format_version: self.format_version,
            revision: self.revision,
            vault_key_version: self.vault_key_version,
            created_at,
            accounts: self.accounts.values().cloned().collect(),
            nodes: self.nodes.values().cloned().collect(),
            parts: self.parts.values().flatten().cloned().collect(),
            storage_config: self.storage_config.clone(),
            pending_ops: self.pending_ops.values().cloned().collect(),
        }
    }
}

impl fmt::Debug for VaultState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("VaultState")
            .field("vault_id", &self.vault_id)
            .field("revision", &self.revision)
            .field("vault_key_version", &self.vault_key_version)
            .field("accounts", &self.accounts.len())
            .field("nodes", &self.nodes.len())
            .field("file_part_sets", &self.parts.len())
            .field("pending_ops", &self.pending_ops.len())
            .field("root", &self.root)
            .field("open_rotation", &self.open_rotation)
            .finish()
    }
}

pub fn replay(
    snapshot: &SnapshotPayload,
    records: &[ChangeRecordHeader],
) -> Result<VaultState, Error> {
    let mut state = VaultState::from_snapshot(snapshot.clone())?;
    for record in records {
        state = state.apply_change_record(record)?;
    }
    Ok(state)
}

pub(crate) fn rotation_from_pending(
    pending_ops: &BTreeMap<Uuid, PendingVaultOpSummary>,
) -> Option<RotationScope> {
    if pending_ops.values().any(|summary| summary.kind == PendingVaultOpKind::VaultKeyRotation) {
        Some(RotationScope::VaultKey)
    } else {
        None
    }
}

fn single_root(nodes: &BTreeMap<NodeId, NodeRecord>) -> Result<NodeId, Error> {
    nodes
        .values()
        .find(|node| node.parent_id.is_none())
        .map(|node| node.node_id)
        .ok_or_else(Error::invariant)
}

fn validate_tree(nodes: &BTreeMap<NodeId, NodeRecord>) -> Result<(), Error> {
    let mut done: BTreeSet<NodeId> = BTreeSet::new();
    for start in nodes.keys() {
        if done.contains(start) {
            continue;
        }
        let mut path = Vec::new();
        let mut current = Some(*start);
        while let Some(node_id) = current {
            if done.contains(&node_id) {
                break;
            }
            if path.contains(&node_id) {
                return Err(Error::cycle());
            }
            let node = nodes.get(&node_id).ok_or_else(Error::parent_missing)?;
            path.push(node_id);
            current = node.parent_id;
        }
        done.extend(path);
    }
    Ok(())
}

fn accept_format_version(
    current: VaultFormatVersion,
    requested: VaultFormatVersion,
) -> Result<VaultFormatVersion, Error> {
    if requested.0 < current.0 {
        return Err(Error::format_downgrade());
    }
    Ok(requested)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_version_never_moves_downward() {
        assert_eq!(
            accept_format_version(VaultFormatVersion(2), VaultFormatVersion(1)).unwrap_err().code(),
            "vault.replay.format_downgrade"
        );
        assert_eq!(
            accept_format_version(VaultFormatVersion(1), VaultFormatVersion(1)).unwrap(),
            VaultFormatVersion(1)
        );
        assert_eq!(
            accept_format_version(VaultFormatVersion(1), VaultFormatVersion(2)).unwrap(),
            VaultFormatVersion(2)
        );
    }
}

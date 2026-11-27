use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use uuid::Uuid;

use unifs_types::{
    AccountId, AccountRecord, AccountRole, FileId, KeyVersion, NodeId, NodeKind, NodeRecord,
    PartRecord, PendingVaultOpKind, PendingVaultOpSummary, RotationScope, SnapshotPayload,
    StorageConfig, Timestamp, ValidateShape, VaultFormatVersion, VaultId, VaultRevision,
};

use crate::error::Error;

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
            if accounts.insert(account.account_id, account).is_some() {
                return Err(Error::invariant());
            }
        }
        if accounts.values().filter(|account| account.role == AccountRole::Master).count() != 1 {
            return Err(Error::invariant());
        }

        let mut nodes = BTreeMap::new();
        for node in snapshot.nodes {
            if nodes.insert(node.node_id, node).is_some() {
                return Err(Error::invariant());
            }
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
        validate_tree(&nodes, root)?;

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
            if pending_ops.insert(summary.op_id, summary).is_some() {
                return Err(Error::invariant());
            }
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
    let mut roots = nodes.values().filter(|node| node.parent_id.is_none());
    let root = roots.next().ok_or_else(Error::invariant)?;
    if roots.next().is_some() || root.kind != NodeKind::Folder {
        return Err(Error::invariant());
    }
    Ok(root.node_id)
}

fn validate_tree(nodes: &BTreeMap<NodeId, NodeRecord>, root: NodeId) -> Result<(), Error> {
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
    if !done.contains(&root) {
        return Err(Error::invariant());
    }
    Ok(())
}

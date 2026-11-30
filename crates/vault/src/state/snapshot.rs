use std::collections::BTreeMap;

use types::{NodeId, NodeKind, PartRecord, SnapshotPayload, Timestamp, ValidateShape};

use crate::error::Error;

use super::{rotation_from_pending, single_root, validate_tree, VaultState};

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
}

impl VaultState {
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

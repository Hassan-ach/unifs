use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use uuid::Uuid;

use types::{
    AccountId, AccountRecord, ChangeRecordHeader, DeviceId, FileId, KeyVersion, NodeId, NodeRecord,
    PartRecord, PendingVaultOpKind, PendingVaultOpSummary, RotationScope, SnapshotPayload,
    StorageConfig, VaultFormatVersion, VaultId, VaultRevision,
};

use crate::error::Error;

mod apply;
mod snapshot;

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

pub(super) fn single_root(nodes: &BTreeMap<NodeId, NodeRecord>) -> Result<NodeId, Error> {
    nodes
        .values()
        .find(|node| node.parent_id.is_none())
        .map(|node| node.node_id)
        .ok_or_else(Error::invariant)
}

pub(super) fn validate_tree(nodes: &BTreeMap<NodeId, NodeRecord>) -> Result<(), Error> {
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

pub(super) fn accept_format_version(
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

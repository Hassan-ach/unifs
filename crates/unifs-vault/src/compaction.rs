use std::collections::BTreeSet;

use unifs_types::{Timestamp, VaultRevision};

use crate::error::Error;
use crate::names::{ChangeRecordName, SnapshotObjectName};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompactionPolicy {
    max_records: u32,
    max_age_ms: u64,
    keep_snapshots: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotRef {
    name: SnapshotObjectName,
    created_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompactionPlan {
    target_revision: VaultRevision,
    snapshot_to_write: Option<SnapshotObjectName>,
    change_records_to_delete: Vec<ChangeRecordName>,
    snapshots_to_delete: Vec<SnapshotObjectName>,
}

impl CompactionPolicy {
    pub fn new(max_records: u32, max_age_ms: u64, keep_snapshots: u32) -> Result<Self, Error> {
        if max_records == 0 || max_age_ms == 0 || keep_snapshots == 0 {
            return Err(Error::compaction_policy());
        }
        Ok(Self { max_records, max_age_ms, keep_snapshots })
    }

    #[must_use]
    pub fn max_records(&self) -> u32 {
        self.max_records
    }

    #[must_use]
    pub fn max_age_ms(&self) -> u64 {
        self.max_age_ms
    }

    #[must_use]
    pub fn keep_snapshots(&self) -> u32 {
        self.keep_snapshots
    }
}

impl SnapshotRef {
    #[must_use]
    pub fn new(name: SnapshotObjectName, created_at: Timestamp) -> Self {
        Self { name, created_at }
    }

    #[must_use]
    pub fn name(&self) -> SnapshotObjectName {
        self.name
    }

    #[must_use]
    pub fn created_at(&self) -> Timestamp {
        self.created_at
    }
}

impl CompactionPlan {
    #[must_use]
    pub fn target_revision(&self) -> VaultRevision {
        self.target_revision
    }

    #[must_use]
    pub fn snapshot_to_write(&self) -> Option<SnapshotObjectName> {
        self.snapshot_to_write
    }

    #[must_use]
    pub fn change_records_to_delete(&self) -> &[ChangeRecordName] {
        &self.change_records_to_delete
    }

    #[must_use]
    pub fn snapshots_to_delete(&self) -> &[SnapshotObjectName] {
        &self.snapshots_to_delete
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.snapshot_to_write.is_none()
            && self.change_records_to_delete.is_empty()
            && self.snapshots_to_delete.is_empty()
    }
}

pub fn plan_compaction(
    policy: &CompactionPolicy,
    now: Timestamp,
    snapshots: &[SnapshotRef],
    records: &[ChangeRecordName],
    live_revision: VaultRevision,
) -> Result<CompactionPlan, Error> {
    let latest = snapshots
        .iter()
        .max_by_key(|snapshot| (snapshot.name.revision().0, snapshot.created_at.unix_ms));
    let base = latest.map(|snapshot| snapshot.name.revision()).unwrap_or(VaultRevision(0));
    if live_revision < base {
        return Err(Error::compaction_stale());
    }

    let mut active: BTreeSet<u64> = BTreeSet::new();
    for record in records {
        let revision = record.revision().0;
        if revision > live_revision.0 {
            return Err(Error::compaction_gap());
        }
        if revision > base.0 {
            active.insert(revision);
        }
    }
    if live_revision.0 > base.0 {
        let expected = live_revision.0 - base.0;
        if active.first().copied() != Some(base.0 + 1)
            || u64::try_from(active.len()).map_err(|_| Error::compaction_gap())? != expected
        {
            return Err(Error::compaction_gap());
        }
    } else if !active.is_empty() {
        return Err(Error::compaction_gap());
    }

    let target_name = SnapshotObjectName::new(live_revision);
    let existing_target = snapshots.iter().any(|snapshot| snapshot.name == target_name);
    let age_ms = latest
        .map(|snapshot| now.unix_ms.saturating_sub(snapshot.created_at.unix_ms).max(0))
        .and_then(|age| u64::try_from(age).ok())
        .unwrap_or(0);
    let active_count = u64::try_from(active.len()).map_err(|_| Error::compaction_gap())?;
    let count_trigger = active_count >= u64::from(policy.max_records);
    let age_trigger = !active.is_empty() && age_ms >= policy.max_age_ms;
    let missing_snapshot_trigger = snapshots.is_empty() && live_revision.0 > 0;
    let cleanup = existing_target && !records.is_empty();

    if !(missing_snapshot_trigger || count_trigger || age_trigger || cleanup) {
        return Ok(CompactionPlan {
            target_revision: live_revision,
            snapshot_to_write: None,
            change_records_to_delete: Vec::new(),
            snapshots_to_delete: Vec::new(),
        });
    }

    let snapshot_to_write = if existing_target { None } else { Some(target_name) };
    let mut change_records_to_delete: Vec<ChangeRecordName> =
        records.iter().copied().filter(|record| record.revision() <= live_revision).collect();
    change_records_to_delete.sort();

    let mut all_snapshots: BTreeSet<SnapshotObjectName> =
        snapshots.iter().map(|snapshot| snapshot.name).collect();
    all_snapshots.insert(target_name);
    let mut newest: Vec<SnapshotObjectName> = all_snapshots.into_iter().collect();
    newest.sort();
    newest.reverse();
    let keep = usize::try_from(policy.keep_snapshots).unwrap_or(usize::MAX);
    let mut snapshots_to_delete: Vec<SnapshotObjectName> = newest.into_iter().skip(keep).collect();
    snapshots_to_delete.sort();

    Ok(CompactionPlan {
        target_revision: live_revision,
        snapshot_to_write,
        change_records_to_delete,
        snapshots_to_delete,
    })
}

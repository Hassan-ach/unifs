#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use proptest::prelude::*;

use support::*;

use unifs_types::{ErrorKind, VaultRevision};

use unifs_vault::{
    plan_compaction, ChangeRecordName, CompactionPolicy, SnapshotObjectName, SnapshotRef,
};

fn record_name(revision: u64, suffix: u8) -> ChangeRecordName {
    ChangeRecordName::from_suffix(VaultRevision(revision), [0, 0, 0, suffix])
}

fn snapshot_ref(revision: u64, created_at: i64) -> SnapshotRef {
    SnapshotRef::new(SnapshotObjectName::new(VaultRevision(revision)), timestamp(created_at))
}

fn snapshot_name(revision: u64) -> SnapshotObjectName {
    SnapshotObjectName::new(VaultRevision(revision))
}

fn policy(max_records: u32, max_age_ms: u64, keep: u32) -> CompactionPolicy {
    CompactionPolicy::new(max_records, max_age_ms, keep).unwrap()
}

#[test]
fn policy_rejects_zero_limits() {
    assert_eq!(CompactionPolicy::new(0, 1, 1).unwrap_err().code(), "vault.compaction.policy");
    assert_eq!(CompactionPolicy::new(1, 0, 1).unwrap_err().code(), "vault.compaction.policy");
    assert_eq!(CompactionPolicy::new(1, 1, 0).unwrap_err().code(), "vault.compaction.policy");
    let error = CompactionPolicy::new(0, 1, 1).unwrap_err();
    assert_eq!(error.stable_kind(), ErrorKind::Bug);
}

#[test]
fn record_count_at_the_boundary_triggers_compaction() {
    let snapshots = [snapshot_ref(1, NOW_MS)];
    let records = [record_name(2, 1), record_name(3, 2)];
    let plan = plan_compaction(
        &policy(2, 1_000_000, 1),
        timestamp(NOW_MS),
        &snapshots,
        &records,
        VaultRevision(3),
    )
    .unwrap();
    assert_eq!(plan.target_revision(), VaultRevision(3));
    assert_eq!(plan.snapshot_to_write(), Some(snapshot_name(3)));
    assert_eq!(plan.change_records_to_delete(), records);
    assert_eq!(plan.snapshots_to_delete(), [snapshot_name(1)]);
}

#[test]
fn a_count_below_the_boundary_does_not_trigger() {
    let snapshots = [snapshot_ref(1, NOW_MS)];
    let records = [record_name(2, 1)];
    let plan = plan_compaction(
        &policy(2, 1_000_000, 3),
        timestamp(NOW_MS),
        &snapshots,
        &records,
        VaultRevision(2),
    )
    .unwrap();
    assert!(plan.is_empty());
    assert_eq!(plan.target_revision(), VaultRevision(2));
}

#[test]
fn age_triggers_with_at_least_one_record() {
    let snapshots = [snapshot_ref(1, NOW_MS - 5_000)];
    let records = [record_name(2, 1)];
    let plan = plan_compaction(
        &policy(100, 1_000, 3),
        timestamp(NOW_MS),
        &snapshots,
        &records,
        VaultRevision(2),
    )
    .unwrap();
    assert_eq!(plan.snapshot_to_write(), Some(snapshot_name(2)));
    assert_eq!(plan.change_records_to_delete(), records);
}

#[test]
fn age_without_records_does_not_trigger() {
    let snapshots = [snapshot_ref(1, NOW_MS - 5_000)];
    let plan = plan_compaction(
        &policy(100, 1_000, 3),
        timestamp(NOW_MS),
        &snapshots,
        &[],
        VaultRevision(1),
    )
    .unwrap();
    assert!(plan.is_empty());
}

#[test]
fn a_missing_snapshot_triggers_when_records_exist() {
    let records = [record_name(1, 1), record_name(2, 2), record_name(3, 3)];
    let plan = plan_compaction(
        &policy(100, 1_000_000, 3),
        timestamp(NOW_MS),
        &[],
        &records,
        VaultRevision(3),
    )
    .unwrap();
    assert_eq!(plan.snapshot_to_write(), Some(snapshot_name(3)));
    assert_eq!(plan.change_records_to_delete(), records);
    assert!(plan.snapshots_to_delete().is_empty());
}

#[test]
fn a_missing_snapshot_and_no_records_is_not_a_compaction() {
    let plan =
        plan_compaction(&policy(100, 1_000_000, 3), timestamp(NOW_MS), &[], &[], VaultRevision(0))
            .unwrap();
    assert!(plan.is_empty());
}

#[test]
fn a_live_revision_behind_the_snapshot_is_stale() {
    let snapshots = [snapshot_ref(5, NOW_MS)];
    let error =
        plan_compaction(&policy(2, 1_000, 3), timestamp(NOW_MS), &snapshots, &[], VaultRevision(4))
            .unwrap_err();
    assert_eq!(error.code(), "vault.compaction.stale");
    assert_eq!(error.stable_kind(), ErrorKind::Integrity);
}

#[test]
fn a_gap_in_record_revisions_is_a_conflict() {
    let snapshots = [snapshot_ref(1, NOW_MS)];
    let records = [record_name(2, 1), record_name(4, 2)];
    let error = plan_compaction(
        &policy(2, 1_000, 3),
        timestamp(NOW_MS),
        &snapshots,
        &records,
        VaultRevision(4),
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.compaction.gap");
    assert_eq!(error.stable_kind(), ErrorKind::Conflict);
}

#[test]
fn a_record_above_the_live_revision_is_a_gap() {
    let snapshots = [snapshot_ref(1, NOW_MS)];
    let records = [record_name(2, 1), record_name(5, 2)];
    let error = plan_compaction(
        &policy(2, 1_000, 3),
        timestamp(NOW_MS),
        &snapshots,
        &records,
        VaultRevision(4),
    )
    .unwrap_err();
    assert_eq!(error.code(), "vault.compaction.gap");
}

#[test]
fn duplicate_record_revisions_are_kept_in_the_deletion_set() {
    let snapshots = [snapshot_ref(1, NOW_MS)];
    let records = [record_name(2, 9), record_name(2, 1), record_name(3, 0)];
    let plan = plan_compaction(
        &policy(2, 1_000_000, 3),
        timestamp(NOW_MS),
        &snapshots,
        &records,
        VaultRevision(3),
    )
    .unwrap();
    let deleted: Vec<(u64, [u8; 4])> = plan
        .change_records_to_delete()
        .iter()
        .map(|name| (name.revision().0, name.suffix_bytes()))
        .collect();
    assert_eq!(deleted, [(2, [0, 0, 0, 1]), (2, [0, 0, 0, 9]), (3, [0, 0, 0, 0])]);
}

#[test]
fn retention_keeps_the_newest_snapshots_counting_the_target() {
    let snapshots = [snapshot_ref(1, NOW_MS), snapshot_ref(2, NOW_MS), snapshot_ref(3, NOW_MS)];
    let records = [record_name(4, 1)];
    let plan = plan_compaction(
        &policy(1, 1_000_000, 3),
        timestamp(NOW_MS),
        &snapshots,
        &records,
        VaultRevision(4),
    )
    .unwrap();
    assert_eq!(plan.snapshots_to_delete(), [snapshot_name(1)]);

    let plan = plan_compaction(
        &policy(1, 1_000_000, 1),
        timestamp(NOW_MS),
        &snapshots,
        &records,
        VaultRevision(4),
    )
    .unwrap();
    assert_eq!(plan.snapshots_to_delete(), [snapshot_name(1), snapshot_name(2), snapshot_name(3)]);
}

#[test]
fn an_existing_target_snapshot_skips_the_write_and_cleans_up() {
    let snapshots = [snapshot_ref(1, NOW_MS), snapshot_ref(4, NOW_MS)];
    let records = [record_name(2, 1), record_name(3, 2), record_name(4, 3)];
    let plan = plan_compaction(
        &policy(100, 1_000_000, 1),
        timestamp(NOW_MS),
        &snapshots,
        &records,
        VaultRevision(4),
    )
    .unwrap();
    assert_eq!(plan.snapshot_to_write(), None);
    assert_eq!(plan.change_records_to_delete(), records);
    assert_eq!(plan.snapshots_to_delete(), [snapshot_name(1)]);
}

#[test]
fn duplicate_compaction_plans_are_identical() {
    let snapshots = [snapshot_ref(1, NOW_MS)];
    let records = [record_name(2, 1), record_name(3, 2)];
    let first = plan_compaction(
        &policy(2, 1_000_000, 2),
        timestamp(NOW_MS),
        &snapshots,
        &records,
        VaultRevision(3),
    )
    .unwrap();
    let second = plan_compaction(
        &policy(2, 1_000_000, 2),
        timestamp(NOW_MS),
        &snapshots,
        &records,
        VaultRevision(3),
    )
    .unwrap();
    assert_eq!(first, second);
}

#[test]
fn snapshot_deletions_are_sorted_ascending() {
    let snapshots = [snapshot_ref(3, NOW_MS), snapshot_ref(1, NOW_MS), snapshot_ref(2, NOW_MS)];
    let records = [record_name(4, 1)];
    let plan = plan_compaction(
        &policy(1, 1_000_000, 1),
        timestamp(NOW_MS),
        &snapshots,
        &records,
        VaultRevision(4),
    )
    .unwrap();
    assert_eq!(plan.snapshots_to_delete(), [snapshot_name(1), snapshot_name(2), snapshot_name(3)]);
}

#[test]
fn a_future_snapshot_creation_time_has_zero_age() {
    let snapshots = [snapshot_ref(1, NOW_MS + 10_000)];
    let records = [record_name(2, 1)];
    let plan = plan_compaction(
        &policy(100, 1_000, 3),
        timestamp(NOW_MS),
        &snapshots,
        &records,
        VaultRevision(2),
    )
    .unwrap();
    assert!(plan.is_empty());
}

proptest! {
    #[test]
    fn compaction_planning_is_deterministic(
        base in 0u64..50,
        count in 0u64..10,
        keep in 1u32..5,
        max_records in 1u32..10,
        max_age in 1u64..100_000,
        suffix_seed in any::<u64>(),
    ) {
        let records: Vec<ChangeRecordName> = (0..count)
            .map(|offset| {
                let suffix = suffix_seed.wrapping_add(offset).to_le_bytes();
                ChangeRecordName::from_suffix(
                    VaultRevision(base + 1 + offset),
                    [suffix[0], suffix[1], suffix[2], suffix[3]],
                )
            })
            .collect();
        let snapshots = if base == 0 {
            Vec::new()
        } else {
            vec![snapshot_ref(base, NOW_MS - i64::try_from(max_age / 2).unwrap_or(0))]
        };
        let live = VaultRevision(base + count);
        let policy = policy(max_records, max_age, keep);

        let first = plan_compaction(&policy, timestamp(NOW_MS), &snapshots, &records, live).unwrap();
        let second = plan_compaction(&policy, timestamp(NOW_MS), &snapshots, &records, live).unwrap();
        prop_assert_eq!(&first, &second);
        prop_assert_eq!(first.target_revision(), live);

        if let Some(name) = first.snapshot_to_write() {
            prop_assert_eq!(name.revision(), live);
        }
        prop_assert!(!first.snapshots_to_delete().contains(&snapshot_name(live.0)));

        let mut sorted = first.change_records_to_delete().to_vec();
        sorted.sort();
        prop_assert_eq!(first.change_records_to_delete(), sorted.as_slice());
    }
}

#[test]
fn policy_and_snapshot_refs_expose_their_values() {
    let value = policy(4, 5_000, 2);
    assert_eq!(value.max_records(), 4);
    assert_eq!(value.max_age_ms(), 5_000);
    assert_eq!(value.keep_snapshots(), 2);
    let reference = snapshot_ref(7, NOW_MS);
    assert_eq!(reference.name(), snapshot_name(7));
    assert_eq!(reference.created_at(), timestamp(NOW_MS));
}

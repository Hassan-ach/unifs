#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use std::collections::BTreeSet;

use proptest::prelude::*;

use unifs_types::{EnvelopeRevision, LookupId, VaultRevision};

use unifs_vault::{
    plan_mirror, ChangeRecordName, EnvelopeObjectName, SnapshotObjectName, VaultObjectName,
};

fn envelope(revision: u64) -> VaultObjectName {
    VaultObjectName::Envelope(EnvelopeObjectName::new(EnvelopeRevision(revision)))
}

fn snapshot(revision: u64) -> VaultObjectName {
    VaultObjectName::Snapshot(SnapshotObjectName::new(VaultRevision(revision)))
}

fn change(revision: u64, suffix: [u8; 4]) -> VaultObjectName {
    VaultObjectName::ChangeRecord(ChangeRecordName::from_suffix(VaultRevision(revision), suffix))
}

fn recovery(bytes: [u8; 16]) -> VaultObjectName {
    VaultObjectName::RecoveryCopy(LookupId::from_bytes(bytes))
}

#[test]
fn master_objects_missing_from_the_backup_are_copied() {
    let master = [snapshot(1), snapshot(2), change(2, [0, 0, 0, 1])];
    let backup = [snapshot(1), change(2, [0, 0, 0, 1])];
    let plan = plan_mirror(&master, &backup);
    assert_eq!(plan.copy(), [snapshot(2)]);
    assert!(plan.delete().is_empty());
    assert!(!plan.is_empty());
}

#[test]
fn backup_objects_missing_from_the_master_are_deleted() {
    let master = [snapshot(1)];
    let backup = [snapshot(1), snapshot(2)];
    let plan = plan_mirror(&master, &backup);
    assert!(plan.copy().is_empty());
    assert_eq!(plan.delete(), [snapshot(2)]);
}

#[test]
fn equal_sets_make_an_empty_plan() {
    let objects = [envelope(1), snapshot(1), recovery([1; 16])];
    let plan = plan_mirror(&objects, &objects);
    assert!(plan.is_empty());
}

#[test]
fn duplicate_names_collapse() {
    let master = [snapshot(1), snapshot(1), recovery([2; 16]), recovery([2; 16])];
    let plan = plan_mirror(&master, &[]);
    assert_eq!(plan.copy(), [snapshot(1), recovery([2; 16])]);
}

#[test]
fn object_kind_is_part_of_identity() {
    let master = [envelope(1), snapshot(1), change(1, [0; 4])];
    let backup = [snapshot(1)];
    let plan = plan_mirror(&master, &backup);
    assert_eq!(plan.copy(), [envelope(1), change(1, [0; 4])]);
}

#[test]
fn disabling_the_backup_deletes_every_mirrored_object() {
    let backup = [envelope(4), snapshot(4), change(4, [9, 9, 9, 9]), recovery([3; 16])];
    let plan = plan_mirror(&[], &backup);
    assert!(plan.copy().is_empty());
    assert_eq!(plan.delete().len(), 4);
    assert_eq!(plan.delete(), backup);
}

#[test]
fn plan_ordering_is_kind_then_name() {
    let master = [recovery([0; 16]), change(1, [0; 4]), snapshot(1), envelope(1)];
    let plan = plan_mirror(&master, &[]);
    assert_eq!(plan.copy(), [envelope(1), snapshot(1), change(1, [0; 4]), recovery([0; 16])]);
}

#[test]
fn repeated_planning_is_deterministic() {
    let master = [snapshot(2), snapshot(1), envelope(3)];
    let backup = [snapshot(1), recovery([4; 16])];
    let first = plan_mirror(&master, &backup);
    let second = plan_mirror(&master, &backup);
    assert_eq!(first, second);
}

fn name_strategy() -> impl Strategy<Value = VaultObjectName> {
    (0u8..4, any::<u64>(), any::<[u8; 4]>(), any::<[u8; 16]>()).prop_map(
        |(kind, revision, suffix, lookup)| match kind {
            0 => envelope(revision),
            1 => snapshot(revision),
            2 => change(revision, suffix),
            _ => recovery(lookup),
        },
    )
}

proptest! {
    #[test]
    fn copy_and_delete_are_disjoint_and_reconstruct_both_sides(
        master in proptest::collection::vec(name_strategy(), 0..24),
        backup in proptest::collection::vec(name_strategy(), 0..24),
    ) {
        let plan = plan_mirror(&master, &backup);
        let master_set: BTreeSet<VaultObjectName> = master.into_iter().collect();
        let backup_set: BTreeSet<VaultObjectName> = backup.into_iter().collect();

        for copied in plan.copy() {
            prop_assert!(!backup_set.contains(copied));
            prop_assert!(master_set.contains(copied));
        }
        for deleted in plan.delete() {
            prop_assert!(!master_set.contains(deleted));
            prop_assert!(backup_set.contains(deleted));
        }
        let copy_set: BTreeSet<VaultObjectName> = plan.copy().iter().copied().collect();
        let delete_set: BTreeSet<VaultObjectName> = plan.delete().iter().copied().collect();
        prop_assert!(copy_set.is_disjoint(&delete_set));

        let expected_copy: BTreeSet<VaultObjectName> =
            master_set.difference(&backup_set).copied().collect();
        let expected_delete: BTreeSet<VaultObjectName> =
            backup_set.difference(&master_set).copied().collect();
        prop_assert_eq!(copy_set, expected_copy);
        prop_assert_eq!(delete_set, expected_delete);
    }
}

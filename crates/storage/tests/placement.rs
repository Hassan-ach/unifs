#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use storage::{
    plan_consolidation, plan_migration, plan_placement, AccountCapacity, AccountSpace,
    MigrationPart, PartIndex,
};
use types::{AccountId, AccountStatus, FileId};

fn account(id: &str) -> AccountId {
    AccountId::parse_str(id).expect("valid account id")
}

fn file_id(id: &str) -> FileId {
    FileId::parse_str(id).expect("valid file id")
}

fn space(
    id: &str,
    priority: u32,
    capacity: AccountCapacity,
    reserved: u64,
    headroom: u64,
) -> AccountSpace {
    AccountSpace {
        account_id: account(id),
        status: AccountStatus::Active,
        priority,
        capacity,
        reserved_bytes: reserved,
        headroom_bytes: headroom,
    }
}

const A: &str = "00000000-0000-0000-0000-000000000001";
const B: &str = "00000000-0000-0000-0000-000000000002";
const C: &str = "00000000-0000-0000-0000-000000000003";
const D: &str = "00000000-0000-0000-0000-000000000004";

#[test]
fn a_single_account_holds_the_whole_file_when_it_fits() {
    let accounts = vec![space(A, 1, AccountCapacity::Known(100), 0, 0)];
    let plan = plan_placement(60, &accounts).expect("plan");
    assert_eq!(plan.parts.len(), 1);
    assert_eq!(plan.parts[0].part_index, PartIndex(0));
    assert_eq!(plan.parts[0].byte_offset, 0);
    assert_eq!(plan.parts[0].byte_length, 60);
    assert_eq!(plan.parts[0].account_id, account(A));
}

#[test]
fn best_fit_chooses_the_smallest_free_space_that_fits() {
    let accounts = vec![
        space(A, 1, AccountCapacity::Known(100), 0, 0),
        space(B, 1, AccountCapacity::Known(60), 0, 0),
        space(C, 1, AccountCapacity::Known(80), 0, 0),
    ];
    let plan = plan_placement(50, &accounts).expect("plan");
    assert_eq!(plan.parts.len(), 1);
    assert_eq!(plan.parts[0].account_id, account(B));
}

#[test]
fn equal_free_space_uses_priority_then_account_id() {
    let accounts = vec![
        space(B, 2, AccountCapacity::Known(50), 0, 0),
        space(A, 2, AccountCapacity::Known(50), 0, 0),
        space(C, 1, AccountCapacity::Known(50), 0, 0),
    ];
    let plan = plan_placement(10, &accounts).expect("plan");
    assert_eq!(plan.parts[0].account_id, account(C));

    let tie = vec![
        space(B, 2, AccountCapacity::Known(50), 0, 0),
        space(A, 2, AccountCapacity::Known(50), 0, 0),
    ];
    let plan = plan_placement(10, &tie).expect("plan");
    assert_eq!(plan.parts[0].account_id, account(A));
}

#[test]
fn inactive_and_unknown_capacity_accounts_are_excluded() {
    let mut inactive = space(A, 1, AccountCapacity::Known(1000), 0, 0);
    inactive.status = AccountStatus::Disconnected;
    let accounts = vec![
        inactive,
        space(B, 1, AccountCapacity::Unknown, 0, 0),
        space(C, 2, AccountCapacity::Known(30), 0, 0),
    ];
    let plan = plan_placement(20, &accounts).expect("plan");
    assert_eq!(plan.parts[0].account_id, account(C));
}

#[test]
fn reservations_and_headroom_reduce_free_space() {
    let accounts = vec![space(A, 1, AccountCapacity::Known(100), 30, 20)];
    let plan = plan_placement(50, &accounts).expect("plan");
    assert_eq!(plan.parts[0].byte_length, 50);

    assert!(plan_placement(51, &accounts).is_err());
}

#[test]
fn unlimited_capacity_is_a_fallback_behind_a_finite_account() {
    let accounts = vec![
        space(A, 1, AccountCapacity::Unlimited, 0, 0),
        space(B, 2, AccountCapacity::Known(1000), 0, 0),
    ];
    let plan = plan_placement(10, &accounts).expect("plan");
    assert_eq!(plan.parts[0].account_id, account(B));

    let only_unlimited = vec![space(A, 1, AccountCapacity::Unlimited, 0, 0)];
    let plan = plan_placement(10, &only_unlimited).expect("plan");
    assert_eq!(plan.parts[0].account_id, account(A));
}

#[test]
fn no_single_account_fits_and_the_split_uses_the_most_free_space_first() {
    let accounts = vec![
        space(A, 1, AccountCapacity::Known(30), 0, 0),
        space(B, 2, AccountCapacity::Known(50), 0, 0),
        space(C, 3, AccountCapacity::Known(30), 0, 0),
    ];
    let plan = plan_placement(100, &accounts).expect("plan");
    assert_eq!(plan.parts.len(), 3);
    assert_eq!(plan.parts[0].account_id, account(B));
    assert_eq!(plan.parts[0].byte_length, 50);
    assert_eq!(plan.parts[0].byte_offset, 0);
    assert_eq!(plan.parts[1].byte_offset, 50);
    assert_eq!(plan.parts[2].byte_offset, 80);
    let total: u64 = plan.parts.iter().map(|part| part.byte_length).sum();
    assert_eq!(total, 100);
}

#[test]
fn a_part_never_exceeds_its_account_free_space() {
    let accounts = vec![
        space(A, 1, AccountCapacity::Known(30), 5, 5),
        space(B, 2, AccountCapacity::Known(50), 0, 10),
    ];
    let plan = plan_placement(60, &accounts).expect("plan");
    for part in &plan.parts {
        let limit = if part.account_id == account(A) { 20 } else { 40 };
        assert!(part.byte_length <= limit);
    }
}

#[test]
fn insufficient_space_reports_required_and_available() {
    let accounts = vec![
        space(A, 1, AccountCapacity::Known(60), 0, 0),
        space(B, 2, AccountCapacity::Known(30), 0, 0),
    ];
    match plan_placement(100, &accounts) {
        Err(storage::Error::InsufficientSpace { required, available }) => {
            assert_eq!(required, 100);
            assert_eq!(available, 90);
        }
        other => panic!("unexpected result: {other:?}"),
    }
}

#[test]
fn a_zero_sized_object_has_no_parts() {
    let accounts = vec![space(A, 1, AccountCapacity::Known(0), 0, 0)];
    let plan = plan_placement(0, &accounts).expect("plan");
    assert!(plan.parts.is_empty());
}

#[test]
fn duplicate_account_ids_are_rejected() {
    let accounts = vec![
        space(A, 1, AccountCapacity::Known(10), 0, 0),
        space(A, 2, AccountCapacity::Known(10), 0, 0),
    ];
    assert!(matches!(plan_placement(5, &accounts), Err(storage::Error::PlacementOverflow)));
}

#[test]
fn migration_moves_a_part_whole_when_one_account_fits() {
    let parts = vec![MigrationPart {
        file_id: file_id("10000000-0000-0000-0000-000000000001"),
        part_index: PartIndex(0),
        byte_offset: 0,
        byte_length: 40,
    }];
    let accounts = vec![space(A, 1, AccountCapacity::Known(100), 0, 0)];
    let plan = plan_migration(&parts, &accounts).expect("plan");
    assert_eq!(plan.segments.len(), 1);
    assert_eq!(plan.segments[0].account_id, account(A));
    assert_eq!(plan.segments[0].byte_length, 40);
}

#[test]
fn migration_splits_a_part_and_preserves_file_offsets() {
    let parts = vec![MigrationPart {
        file_id: file_id("10000000-0000-0000-0000-000000000001"),
        part_index: PartIndex(2),
        byte_offset: 100,
        byte_length: 50,
    }];
    let accounts = vec![
        space(A, 1, AccountCapacity::Known(30), 0, 0),
        space(B, 2, AccountCapacity::Known(40), 0, 0),
    ];
    let plan = plan_migration(&parts, &accounts).expect("plan");
    assert_eq!(plan.segments.len(), 2);
    assert_eq!(plan.segments[0].account_id, account(B));
    assert_eq!(plan.segments[0].byte_offset, 100);
    assert_eq!(plan.segments[0].source_byte_offset, 100);
    assert_eq!(plan.segments[0].byte_length, 40);
    assert_eq!(plan.segments[1].account_id, account(A));
    assert_eq!(plan.segments[1].byte_offset, 140);
    assert_eq!(plan.segments[1].source_byte_offset, 140);
    assert_eq!(plan.segments[1].byte_length, 10);
}

#[test]
fn migration_consumes_space_across_parts() {
    let parts = vec![
        MigrationPart {
            file_id: file_id("10000000-0000-0000-0000-000000000001"),
            part_index: PartIndex(0),
            byte_offset: 0,
            byte_length: 30,
        },
        MigrationPart {
            file_id: file_id("10000000-0000-0000-0000-000000000001"),
            part_index: PartIndex(1),
            byte_offset: 30,
            byte_length: 30,
        },
    ];
    let accounts = vec![
        space(A, 1, AccountCapacity::Known(40), 0, 0),
        space(B, 2, AccountCapacity::Known(40), 0, 0),
    ];
    let plan = plan_migration(&parts, &accounts).expect("plan");
    let total: u64 = plan.segments.iter().map(|segment| segment.byte_length).sum();
    assert_eq!(total, 60);
    assert!(plan.segments.iter().any(|segment| segment.account_id == account(A)));
    assert!(plan.segments.iter().any(|segment| segment.account_id == account(B)));
}

#[test]
fn migration_returns_no_partial_plan_when_space_is_short() {
    let parts = vec![MigrationPart {
        file_id: file_id("10000000-0000-0000-0000-000000000001"),
        part_index: PartIndex(0),
        byte_offset: 0,
        byte_length: 100,
    }];
    let accounts = vec![space(A, 1, AccountCapacity::Known(40), 0, 0)];
    match plan_migration(&parts, &accounts) {
        Err(storage::Error::InsufficientSpace { required, available }) => {
            assert_eq!(required, 100);
            assert_eq!(available, 40);
        }
        other => panic!("unexpected result: {other:?}"),
    }
}

#[test]
fn consolidation_returns_a_plan_only_when_parts_decrease() {
    let accounts = vec![space(A, 1, AccountCapacity::Known(500), 0, 0)];
    let plan = plan_consolidation(100, 3, &accounts).expect("plan");
    assert!(plan.is_some());
    assert_eq!(plan.expect("plan").parts.len(), 1);

    let unchanged = plan_consolidation(100, 1, &accounts).expect("plan");
    assert!(unchanged.is_none());
}

#[test]
fn consolidation_reports_insufficient_space_as_an_error() {
    let accounts = vec![space(A, 1, AccountCapacity::Known(50), 0, 0)];
    assert!(matches!(
        plan_consolidation(100, 3, &accounts),
        Err(storage::Error::InsufficientSpace { .. })
    ));
}

#[test]
fn deterministic_output_does_not_depend_on_input_order() {
    let accounts = vec![
        space(C, 2, AccountCapacity::Known(50), 0, 0),
        space(A, 1, AccountCapacity::Known(30), 0, 0),
        space(D, 3, AccountCapacity::Known(70), 0, 0),
        space(B, 2, AccountCapacity::Known(50), 0, 0),
    ];
    let mut reversed = accounts.clone();
    reversed.reverse();
    let first = plan_placement(120, &accounts).expect("plan");
    let second = plan_placement(120, &reversed).expect("plan");
    assert_eq!(first, second);
}

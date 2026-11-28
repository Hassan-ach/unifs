#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{account_id, MemoryReservations};
use unifs_storage::{
    aggregate_plan, reconcile_reservations, release_plan, reserve_plan, stale_reservations,
    OperationId, PartIndex, PartPlan, PlacementPlan, Reservation, ReservationStore,
};

fn operation(byte: u8) -> OperationId {
    OperationId::from_bytes([byte; 16])
}

fn plan() -> PlacementPlan {
    PlacementPlan {
        stored_size: 100,
        parts: vec![
            PartPlan {
                part_index: PartIndex(0),
                byte_offset: 0,
                byte_length: 40,
                account_id: account_id("00000000-0000-0000-0000-000000000001"),
            },
            PartPlan {
                part_index: PartIndex(1),
                byte_offset: 40,
                byte_length: 20,
                account_id: account_id("00000000-0000-0000-0000-000000000001"),
            },
            PartPlan {
                part_index: PartIndex(2),
                byte_offset: 60,
                byte_length: 40,
                account_id: account_id("00000000-0000-0000-0000-000000000002"),
            },
        ],
    }
}

#[test]
fn aggregation_sums_parts_per_account() {
    let reservations = aggregate_plan(&operation(1), &plan()).expect("aggregate");
    assert_eq!(reservations.len(), 2);
    assert_eq!(reservations[0].account_id, account_id("00000000-0000-0000-0000-000000000001"));
    assert_eq!(reservations[0].bytes, 60);
    assert_eq!(reservations[1].account_id, account_id("00000000-0000-0000-0000-000000000002"));
    assert_eq!(reservations[1].bytes, 40);
}

#[test]
fn set_is_idempotent_and_reserve_plan_is_repeatable() {
    let store = MemoryReservations::new();
    reserve_plan(&store, &operation(1), &plan()).expect("reserve");
    assert_eq!(store.total(), 100);
    reserve_plan(&store, &operation(1), &plan()).expect("reserve again");
    assert_eq!(store.total(), 100);
    assert_eq!(store.rows().len(), 2);
}

#[test]
fn release_is_idempotent_and_release_plan_clears_every_pair() {
    let store = MemoryReservations::new();
    reserve_plan(&store, &operation(1), &plan()).expect("reserve");
    let account = account_id("00000000-0000-0000-0000-000000000001");
    store.release(&operation(1), &account).expect("release");
    store.release(&operation(1), &account).expect("release again");
    assert_eq!(store.rows().len(), 1);
    release_plan(&store, &operation(1)).expect("release plan");
    assert!(store.rows().is_empty());
    release_plan(&store, &operation(1)).expect("release plan again");
}

#[test]
fn stale_reservations_are_the_transactions_without_live_records() {
    let live = operation(1);
    let dead = operation(2);
    let rows = vec![
        Reservation {
            transaction_id: dead,
            account_id: account_id("00000000-0000-0000-0000-000000000001"),
            bytes: 10,
        },
        Reservation {
            transaction_id: live,
            account_id: account_id("00000000-0000-0000-0000-000000000002"),
            bytes: 20,
        },
    ];
    let stale = stale_reservations(&rows, &[live]);
    assert_eq!(stale.len(), 1);
    assert_eq!(stale[0].transaction_id, dead);
}

#[test]
fn reconciliation_releases_only_stale_transactions() {
    let store = MemoryReservations::new();
    reserve_plan(&store, &operation(1), &plan()).expect("reserve one");
    reserve_plan(&store, &operation(2), &plan()).expect("reserve two");
    assert_eq!(store.total(), 200);
    let released = reconcile_reservations(&store, &[operation(1)]).expect("reconcile");
    assert_eq!(released, 2);
    assert_eq!(store.total(), 100);
    assert!(store.rows().iter().all(|row| row.transaction_id == operation(1)));
    let again = reconcile_reservations(&store, &[operation(1)]).expect("reconcile again");
    assert_eq!(again, 0);
}

#[test]
fn aggregation_rejects_overflow() {
    let plan = PlacementPlan {
        stored_size: u64::MAX,
        parts: vec![
            PartPlan {
                part_index: PartIndex(0),
                byte_offset: 0,
                byte_length: u64::MAX,
                account_id: account_id("00000000-0000-0000-0000-000000000001"),
            },
            PartPlan {
                part_index: PartIndex(1),
                byte_offset: u64::MAX,
                byte_length: 1,
                account_id: account_id("00000000-0000-0000-0000-000000000001"),
            },
        ],
    };
    assert!(aggregate_plan(&operation(1), &plan).is_err());
}

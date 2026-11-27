use std::collections::{HashMap, HashSet};

use unifs_types::AccountId;

use crate::error::Error;
use crate::ids::OperationId;
use crate::placement::PlacementPlan;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reservation {
    pub transaction_id: OperationId,
    pub account_id: AccountId,
    pub bytes: u64,
}

pub trait ReservationStore: Send + Sync {
    fn set(&self, reservation: &Reservation) -> Result<(), Error>;

    fn release(&self, transaction_id: &OperationId, account_id: &AccountId) -> Result<(), Error>;

    fn release_transaction(&self, transaction_id: &OperationId) -> Result<(), Error>;

    fn list(&self) -> Result<Vec<Reservation>, Error>;
}

pub fn aggregate_plan(
    transaction_id: &OperationId,
    plan: &PlacementPlan,
) -> Result<Vec<Reservation>, Error> {
    let mut totals: HashMap<AccountId, u64> = HashMap::new();
    for part in &plan.parts {
        let total = totals.entry(part.account_id).or_insert(0);
        *total = total.checked_add(part.byte_length).ok_or(Error::ReservationOverflow)?;
    }
    let mut reservations: Vec<Reservation> = totals
        .into_iter()
        .map(|(account_id, bytes)| Reservation {
            transaction_id: *transaction_id,
            account_id,
            bytes,
        })
        .collect();
    reservations.sort_by(|left, right| {
        left.account_id
            .cmp(&right.account_id)
            .then_with(|| left.transaction_id.cmp(&right.transaction_id))
    });
    Ok(reservations)
}

pub fn reserve_plan(
    store: &dyn ReservationStore,
    transaction_id: &OperationId,
    plan: &PlacementPlan,
) -> Result<(), Error> {
    for reservation in aggregate_plan(transaction_id, plan)? {
        store.set(&reservation)?;
    }
    Ok(())
}

pub fn release_plan(
    store: &dyn ReservationStore,
    transaction_id: &OperationId,
) -> Result<(), Error> {
    store.release_transaction(transaction_id)
}

#[must_use]
pub fn stale_reservations(
    reservations: &[Reservation],
    live_transactions: &[OperationId],
) -> Vec<Reservation> {
    let live: HashSet<OperationId> = live_transactions.iter().copied().collect();
    let mut stale: Vec<Reservation> = reservations
        .iter()
        .filter(|reservation| !live.contains(&reservation.transaction_id))
        .cloned()
        .collect();
    stale.sort_by(|left, right| {
        left.transaction_id
            .cmp(&right.transaction_id)
            .then_with(|| left.account_id.cmp(&right.account_id))
    });
    stale
}

pub fn reconcile_reservations(
    store: &dyn ReservationStore,
    live_transactions: &[OperationId],
) -> Result<usize, Error> {
    let reservations = store.list()?;
    let stale = stale_reservations(&reservations, live_transactions);
    for reservation in &stale {
        store.release(&reservation.transaction_id, &reservation.account_id)?;
    }
    Ok(stale.len())
}

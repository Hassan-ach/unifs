use std::collections::HashSet;

use unifs_types::{AccountId, AccountStatus, FileId, PartIndex};

use crate::error::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountCapacity {
    Known(u64),
    Unlimited,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountSpace {
    pub account_id: AccountId,
    pub status: AccountStatus,
    pub priority: u32,
    pub capacity: AccountCapacity,
    pub reserved_bytes: u64,
    pub headroom_bytes: u64,
}

impl AccountSpace {
    #[must_use]
    pub fn available_bytes(&self) -> u64 {
        let raw = match self.capacity {
            AccountCapacity::Known(bytes) => bytes,
            AccountCapacity::Unlimited => u64::MAX,
            AccountCapacity::Unknown => 0,
        };
        raw.saturating_sub(self.reserved_bytes).saturating_sub(self.headroom_bytes)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartPlan {
    pub part_index: PartIndex,
    pub byte_offset: u64,
    pub byte_length: u64,
    pub account_id: AccountId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacementPlan {
    pub stored_size: u64,
    pub parts: Vec<PartPlan>,
}

impl PlacementPlan {
    #[must_use]
    pub fn part_count(&self) -> usize {
        self.parts.len()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrationPart {
    pub file_id: FileId,
    pub part_index: PartIndex,
    pub byte_offset: u64,
    pub byte_length: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrationSegment {
    pub file_id: FileId,
    pub source_part_index: PartIndex,
    pub source_byte_offset: u64,
    pub account_id: AccountId,
    pub byte_offset: u64,
    pub byte_length: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrationPlan {
    pub segments: Vec<MigrationSegment>,
}

impl MigrationPlan {
    #[must_use]
    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }
}

struct ActiveAccount {
    account_id: AccountId,
    priority: u32,
    free: u64,
}

fn ordered_active(accounts: &[AccountSpace]) -> Result<Vec<ActiveAccount>, Error> {
    let mut seen = HashSet::new();
    let mut active = Vec::new();
    for account in accounts {
        if !seen.insert(account.account_id) {
            return Err(Error::PlacementOverflow);
        }
        if account.status != AccountStatus::Active {
            continue;
        }
        active.push(ActiveAccount {
            account_id: account.account_id,
            priority: account.priority,
            free: account.available_bytes(),
        });
    }
    active.sort_by(|left, right| {
        left.priority.cmp(&right.priority).then_with(|| left.account_id.cmp(&right.account_id))
    });
    Ok(active)
}

fn total_free(accounts: &[ActiveAccount]) -> u64 {
    accounts.iter().fold(0u64, |total, account| total.saturating_add(account.free))
}

fn allocate_part(
    available: &mut [ActiveAccount],
    remaining: &mut u64,
    byte_offset: &mut u64,
    parts: &mut Vec<PartPlan>,
) -> Result<(), Error> {
    let fit = available
        .iter()
        .filter(|account| account.free >= *remaining)
        .min_by(|left, right| {
            left.free
                .cmp(&right.free)
                .then_with(|| left.priority.cmp(&right.priority))
                .then_with(|| left.account_id.cmp(&right.account_id))
        })
        .map(|account| (account.account_id, account.priority));

    if let Some((account_id, _)) = fit {
        if let Some(slot) = available.iter_mut().find(|account| account.account_id == account_id) {
            slot.free -= *remaining;
        }
        let length = *remaining;
        *remaining = 0;
        parts.push(PartPlan {
            part_index: PartIndex(
                u32::try_from(parts.len()).map_err(|_| Error::PlacementOverflow)?,
            ),
            byte_offset: *byte_offset,
            byte_length: length,
            account_id,
        });
        *byte_offset = byte_offset.checked_add(length).ok_or(Error::PlacementOverflow)?;
        return Ok(());
    }

    let mut split: Vec<usize> = (0..available.len()).collect();
    split.sort_by(|left, right| {
        let left_account = available.get(*left);
        let right_account = available.get(*right);
        match (left_account, right_account) {
            (Some(left_account), Some(right_account)) => right_account
                .free
                .cmp(&left_account.free)
                .then_with(|| left_account.priority.cmp(&right_account.priority))
                .then_with(|| left_account.account_id.cmp(&right_account.account_id)),
            _ => std::cmp::Ordering::Equal,
        }
    });

    for index in split {
        if *remaining == 0 {
            break;
        }
        let Some(slot) = available.get_mut(index) else {
            continue;
        };
        if slot.free == 0 {
            continue;
        }
        let length = slot.free.min(*remaining);
        if length == 0 {
            continue;
        }
        let account_id = slot.account_id;
        slot.free -= length;
        parts.push(PartPlan {
            part_index: PartIndex(
                u32::try_from(parts.len()).map_err(|_| Error::PlacementOverflow)?,
            ),
            byte_offset: *byte_offset,
            byte_length: length,
            account_id,
        });
        *byte_offset = byte_offset.checked_add(length).ok_or(Error::PlacementOverflow)?;
        *remaining -= length;
    }

    Ok(())
}

pub fn plan_placement(stored_size: u64, accounts: &[AccountSpace]) -> Result<PlacementPlan, Error> {
    let mut available = ordered_active(accounts)?;
    if stored_size == 0 {
        return Ok(PlacementPlan { stored_size, parts: Vec::new() });
    }
    let fits = available.iter().any(|account| account.free >= stored_size);
    if fits {
        let mut remaining = stored_size;
        let mut offset = 0u64;
        let mut parts = Vec::new();
        allocate_part(&mut available, &mut remaining, &mut offset, &mut parts)?;
        return Ok(PlacementPlan { stored_size, parts });
    }

    let total = total_free(&available);
    if total < stored_size {
        return Err(Error::InsufficientSpace { required: stored_size, available: total });
    }

    let mut remaining = stored_size;
    let mut offset = 0u64;
    let mut parts = Vec::new();
    allocate_part(&mut available, &mut remaining, &mut offset, &mut parts)?;
    if remaining != 0 {
        return Err(Error::InsufficientSpace {
            required: stored_size,
            available: stored_size.saturating_sub(remaining),
        });
    }
    Ok(PlacementPlan { stored_size, parts })
}

fn take_whole_or_split(
    available: &mut [ActiveAccount],
    required: u64,
) -> Result<Vec<(AccountId, u64)>, Error> {
    let mut assigned = Vec::new();
    let fit = available
        .iter()
        .filter(|account| account.free >= required)
        .min_by(|left, right| {
            left.free
                .cmp(&right.free)
                .then_with(|| left.priority.cmp(&right.priority))
                .then_with(|| left.account_id.cmp(&right.account_id))
        })
        .map(|account| account.account_id);

    if let Some(account_id) = fit {
        if let Some(slot) = available.iter_mut().find(|account| account.account_id == account_id) {
            slot.free -= required;
        }
        assigned.push((account_id, required));
        return Ok(assigned);
    }

    let total = total_free(available);
    if total < required {
        return Err(Error::InsufficientSpace { required, available: total });
    }

    let mut remaining = required;
    let mut order: Vec<usize> = (0..available.len()).collect();
    order.sort_by(|left, right| {
        let left_account = available.get(*left);
        let right_account = available.get(*right);
        match (left_account, right_account) {
            (Some(left_account), Some(right_account)) => right_account
                .free
                .cmp(&left_account.free)
                .then_with(|| left_account.priority.cmp(&right_account.priority))
                .then_with(|| left_account.account_id.cmp(&right_account.account_id)),
            _ => std::cmp::Ordering::Equal,
        }
    });
    for index in order {
        if remaining == 0 {
            break;
        }
        let Some(slot) = available.get_mut(index) else {
            continue;
        };
        if slot.free == 0 {
            continue;
        }
        let length = slot.free.min(remaining);
        let account_id = slot.account_id;
        slot.free -= length;
        remaining -= length;
        assigned.push((account_id, length));
    }
    if remaining != 0 {
        return Err(Error::InsufficientSpace { required, available: total });
    }
    Ok(assigned)
}

pub fn plan_migration(
    parts: &[MigrationPart],
    accounts: &[AccountSpace],
) -> Result<MigrationPlan, Error> {
    let mut available = ordered_active(accounts)?;
    let mut segments = Vec::new();
    let mut required_total = 0u64;
    for part in parts {
        if part.byte_length == 0 {
            return Err(Error::InvalidLayout);
        }
        required_total =
            required_total.checked_add(part.byte_length).ok_or(Error::PlacementOverflow)?;
        let assigned = take_whole_or_split(&mut available, part.byte_length)?;
        let mut consumed = 0u64;
        for (account_id, length) in assigned {
            let source_byte_offset =
                part.byte_offset.checked_add(consumed).ok_or(Error::PlacementOverflow)?;
            segments.push(MigrationSegment {
                file_id: part.file_id,
                source_part_index: part.part_index,
                source_byte_offset,
                account_id,
                byte_offset: source_byte_offset,
                byte_length: length,
            });
            consumed = consumed.checked_add(length).ok_or(Error::PlacementOverflow)?;
        }
        if consumed != part.byte_length {
            return Err(Error::InsufficientSpace {
                required: required_total,
                available: required_total.saturating_sub(consumed),
            });
        }
    }
    Ok(MigrationPlan { segments })
}

pub fn plan_consolidation(
    stored_size: u64,
    current_part_count: usize,
    accounts: &[AccountSpace],
) -> Result<Option<PlacementPlan>, Error> {
    if current_part_count == 0 {
        return Err(Error::InvalidLayout);
    }
    let plan = plan_placement(stored_size, accounts)?;
    if plan.part_count() < current_part_count {
        Ok(Some(plan))
    } else {
        Ok(None)
    }
}

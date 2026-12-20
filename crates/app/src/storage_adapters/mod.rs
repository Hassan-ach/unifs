use std::sync::{Arc, Mutex};

use provider_api::StorageProvider;
use storage::{
    AccountCapacity, AccountSpace, CommitSink, CommittedPart, PartRecord, RetryControl,
    RetryFuture, StorageChange,
};
use types::{AccountId, AccountStatus, FileId, PartIndex};

use crate::error::AppError;

#[cfg(test)]
use crate::journal_codec;
#[cfg(test)]
use db::{Database, JournalKind};
#[cfg(test)]
use storage::{JournalRecord, JournalStore, Reservation, ReservationStore};
#[cfg(test)]
use support::Clock;

mod db_ports;

#[cfg(test)]
mod in_memory;

#[cfg(test)]
use in_memory::{MemoryJournalStore, MemoryReservations};

pub(crate) use db_ports::DbStoragePorts;

#[derive(Default)]
pub(crate) struct CapturedCommit {
    inner: Mutex<Option<StorageChange>>,
}

impl CommitSink for CapturedCommit {
    fn commit(&self, change: &StorageChange) -> Result<(), storage::Error> {
        if let Ok(mut inner) = self.inner.lock() {
            *inner = Some(change.clone());
        }
        Ok(())
    }
}

const CANCEL_CHECK_SLICE_MS: u64 = 25;

pub(crate) struct CancelRetry {
    pub cancel: provider_api::CancelFlag,
}

impl RetryControl for CancelRetry {
    fn before_retry(&self, delay_ms: u64) -> RetryFuture<'_> {
        Box::pin(async move {
            let mut remaining = delay_ms;
            loop {
                if self.cancel.is_cancelled() {
                    return Err(storage::Error::Cancelled);
                }
                if remaining == 0 {
                    return Ok(());
                }
                let slice = remaining.min(CANCEL_CHECK_SLICE_MS);
                crate::sleep::sleep_ms(slice).await;
                remaining -= slice;
            }
        })
    }
}

pub(crate) struct CleanupRetry;

impl RetryControl for CleanupRetry {
    fn before_retry(&self, delay_ms: u64) -> RetryFuture<'_> {
        Box::pin(async move {
            crate::sleep::sleep_ms(delay_ms).await;
            Ok(())
        })
    }
}

fn capacity(quota: provider_api::QuotaState) -> AccountCapacity {
    match quota {
        provider_api::QuotaState::Finite { total_bytes, used_bytes } => {
            AccountCapacity::Known(total_bytes.saturating_sub(used_bytes))
        }
        provider_api::QuotaState::Unlimited { .. } => AccountCapacity::Unlimited,
        provider_api::QuotaState::Unknown { .. } => AccountCapacity::Unknown,
    }
}

pub(crate) async fn account_spaces(
    db: &db::Database,
    config: &support::AppConfig,
    providers: &[(AccountId, Arc<dyn StorageProvider>)],
) -> Result<Vec<AccountSpace>, AppError> {
    let mut spaces = Vec::with_capacity(providers.len());
    for (priority, (account_id, provider)) in providers.iter().enumerate() {
        let record = db.account(*account_id)?.ok_or(AppError::AccountNotFound)?;
        if record.status != AccountStatus::Active {
            continue;
        }
        let info = provider.account_info().await?;
        spaces.push(AccountSpace {
            account_id: *account_id,
            status: AccountStatus::Active,
            priority: u32::try_from(priority).unwrap_or(u32::MAX),
            capacity: capacity(info.quota),
            reserved_bytes: db.reserved_bytes(*account_id)?,
            headroom_bytes: config.placement_headroom(),
        });
    }
    Ok(spaces)
}

pub(crate) fn committed_part(file_id: FileId, part: &CommittedPart) -> PartRecord {
    PartRecord {
        file_id,
        part_index: PartIndex(part.part_index.0),
        byte_offset: part.byte_offset,
        byte_length: part.byte_length,
        account_id: part.account_id,
        provider_object_id: part.provider_object_id.clone(),
        cloud_object_name: part.cloud_object_name,
        provider_hash: part.provider_hash.clone(),
        app_hash: Some(part.app_hash.clone()),
        provider_modified_at: part.provider_modified_at.clone(),
        status: part.status,
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod durable_tests;

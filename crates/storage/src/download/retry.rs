use provider_api::{ByteRange, CancelFlag, StorageProvider};
use support::{RetryPolicy, Rng};
use types::PartRecord;

use crate::error::Error;
use crate::event::RetryControl;
use crate::ports::plan_retry;

pub(super) async fn stat_with_retry(
    provider: &dyn StorageProvider,
    part: &PartRecord,
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
    retry: &dyn RetryControl,
    cancel: &CancelFlag,
) -> Result<provider_api::ObjectInfo, Error> {
    let mut attempt = 0u32;
    loop {
        crate::error::check_cancel(cancel)?;
        match provider.stat(&part.provider_object_id).await {
            Ok(info) => return Ok(info),
            Err(error) => {
                let wrapped = Error::Provider(error);
                if plan_retry(&wrapped, attempt, policy, rng, retry).await? {
                    attempt = attempt.saturating_add(1);
                    continue;
                }
                return Err(wrapped);
            }
        }
    }
}

pub(super) async fn open_with_retry<'a>(
    provider: &'a dyn StorageProvider,
    part: &'a PartRecord,
    range: Option<ByteRange>,
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
    retry: &dyn RetryControl,
    cancel: &CancelFlag,
) -> Result<Box<dyn provider_api::DownloadBody>, Error> {
    let mut attempt = 0u32;
    loop {
        crate::error::check_cancel(cancel)?;
        match provider.open_download(&part.provider_object_id, range).await {
            Ok(body) => return Ok(body),
            Err(error) => {
                let wrapped = Error::Provider(error);
                if plan_retry(&wrapped, attempt, policy, rng, retry).await? {
                    attempt = attempt.saturating_add(1);
                    continue;
                }
                return Err(wrapped);
            }
        }
    }
}

pub(super) async fn next_chunk_with_retry(
    body: &mut dyn provider_api::DownloadBody,
    chunk_size: u64,
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
    retry: &dyn RetryControl,
    cancel: &CancelFlag,
) -> Result<Option<Vec<u8>>, Error> {
    let mut attempt = 0u32;
    loop {
        crate::error::check_cancel(cancel)?;
        match body.read_chunk(chunk_size, cancel).await {
            Ok(chunk) if chunk.is_empty() => return Ok(None),
            Ok(chunk) => return Ok(Some(chunk)),
            Err(error) => {
                crate::error::check_cancel(cancel)?;
                let wrapped = Error::Provider(error);
                if plan_retry(&wrapped, attempt, policy, rng, retry).await? {
                    attempt = attempt.saturating_add(1);
                    continue;
                }
                return Err(wrapped);
            }
        }
    }
}

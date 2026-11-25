//! Retry and backoff policy (specs/unifs-support.md §4.4, §6.2–6.3).

use unifs_types::ErrorKind;

use crate::config::AppConfig;
use crate::error::Error;
use crate::rng::Rng;

/// Snapshot of transport retry knobs from a validated [`AppConfig`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    max_retries: u32,
    backoff_base: u64,
    backoff_cap: u64,
}

impl RetryPolicy {
    #[must_use]
    pub fn max_retries(&self) -> u32 {
        self.max_retries
    }

    #[must_use]
    pub fn backoff_base(&self) -> u64 {
        self.backoff_base
    }

    #[must_use]
    pub fn backoff_cap(&self) -> u64 {
        self.backoff_cap
    }
}

/// Outcome of a retry decision (spec §5.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryAction {
    Retry { delay_ms: u64 },
    Wait { delay_ms: u64 },
    Fail,
    UserActionRequired,
}

impl From<&AppConfig> for RetryPolicy {
    fn from(config: &AppConfig) -> Self {
        Self {
            max_retries: config.transport_max_retries(),
            backoff_base: config.transport_backoff_base(),
            backoff_cap: config.transport_backoff_cap(),
        }
    }
}

/// Pure retry table (spec §6.2). For Transient/RateLimited retries, [`retry_decision_with_jitter`]
/// supplies the real delay; the `delay_ms` placeholder here is zero.
#[must_use]
pub fn retry_decision(
    kind: ErrorKind,
    attempt: u32,
    retry_after_ms: Option<u64>,
    policy: &RetryPolicy,
) -> RetryAction {
    let below_max = attempt < policy.max_retries;

    match kind {
        ErrorKind::Transient | ErrorKind::RateLimited if below_max => {
            RetryAction::Retry { delay_ms: 0 }
        }
        ErrorKind::Transient | ErrorKind::RateLimited => RetryAction::Fail,
        ErrorKind::AuthExpired | ErrorKind::UserActionRequired => RetryAction::UserActionRequired,
        ErrorKind::QuotaExceeded if retry_after_ms.is_some() && below_max => {
            let delay = retry_after_ms.unwrap_or(0);
            RetryAction::Wait { delay_ms: delay }
        }
        ErrorKind::QuotaExceeded => RetryAction::Fail,
        ErrorKind::NotFound | ErrorKind::Integrity | ErrorKind::Conflict | ErrorKind::Bug => {
            RetryAction::Fail
        }
    }
}

/// Exponential backoff bound before jitter (spec §6.3).
#[must_use]
pub fn backoff_bound(attempt: u32, policy: &RetryPolicy) -> u64 {
    let base = policy.backoff_base;
    let cap = policy.backoff_cap;
    let exp = 1u64.checked_shl(attempt).unwrap_or(u64::MAX);
    let product = base.saturating_mul(exp);
    product.min(cap)
}

/// Full jitter: uniform delay in `0..=backoff_bound` (spec §6.3).
pub fn jittered_delay(attempt: u32, policy: &RetryPolicy, rng: &mut dyn Rng) -> Result<u64, Error> {
    let bound = backoff_bound(attempt, policy);
    let span = bound.saturating_add(1);
    let draw = rng.next_u64()?;
    Ok(draw % span)
}

/// Combines [`retry_decision`] with jitter when the action is `Retry`.
pub fn retry_decision_with_jitter(
    kind: ErrorKind,
    attempt: u32,
    retry_after_ms: Option<u64>,
    policy: &RetryPolicy,
    rng: &mut dyn Rng,
) -> Result<RetryAction, Error> {
    match retry_decision(kind, attempt, retry_after_ms, policy) {
        RetryAction::Retry { .. } => {
            let delay_ms = jittered_delay(attempt, policy, rng)?;
            Ok(RetryAction::Retry { delay_ms })
        }
        other => Ok(other),
    }
}

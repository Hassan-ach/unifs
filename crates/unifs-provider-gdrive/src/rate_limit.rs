use std::sync::{Arc, Mutex, MutexGuard};

use unifs_provider_api::Error;
use unifs_support::Clock;

pub const ESCALATION_MIN_CONSECUTIVE_UPLOADS: u32 = 3;
pub const ESCALATION_MIN_STREAK_MS: i64 = 1_800_000;
pub const ESCALATED_RETRY_AFTER_MS: u64 = 3_600_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UploadRateLimitState {
    consecutive: u32,
    streak_start_ms: Option<i64>,
}

impl UploadRateLimitState {
    #[must_use]
    pub fn consecutive_uploads(&self) -> u32 {
        self.consecutive
    }

    #[must_use]
    pub fn streak_start_ms(&self) -> Option<i64> {
        self.streak_start_ms
    }

    pub fn observe_rate_limited_upload(&mut self, now_ms: i64) -> bool {
        self.consecutive = self.consecutive.saturating_add(1);
        if self.streak_start_ms.is_none() {
            self.streak_start_ms = Some(now_ms);
        }
        should_escalate_rate_limit(self, now_ms)
    }

    pub fn observe_successful_upload(&mut self) {
        *self = Self::default();
    }
}

#[must_use]
pub fn should_escalate_rate_limit(state: &UploadRateLimitState, now_ms: i64) -> bool {
    if state.consecutive < ESCALATION_MIN_CONSECUTIVE_UPLOADS {
        return false;
    }
    match state.streak_start_ms {
        Some(start) => now_ms.saturating_sub(start) >= ESCALATION_MIN_STREAK_MS,
        None => false,
    }
}

pub fn record_upload_success(state: &mut UploadRateLimitState) {
    state.observe_successful_upload();
}

pub(crate) struct UploadRateLimiter {
    state: Mutex<UploadRateLimitState>,
    clock: Arc<dyn Clock>,
}

impl UploadRateLimiter {
    pub(crate) fn new(clock: Arc<dyn Clock>) -> Self {
        Self { state: Mutex::new(UploadRateLimitState::default()), clock }
    }

    fn lock(&self) -> Result<MutexGuard<'_, UploadRateLimitState>, Error> {
        self.state.lock().map_err(|_| Error::internal())
    }

    pub(crate) fn rate_limited_error(&self) -> Result<Error, Error> {
        let now_ms = self.clock.now().map_err(|_| Error::internal())?.unix_ms;
        let escalated = self.lock()?.observe_rate_limited_upload(now_ms);
        if escalated {
            Ok(Error::quota_exceeded(Some(ESCALATED_RETRY_AFTER_MS)))
        } else {
            Ok(Error::rate_limited(None))
        }
    }

    pub(crate) fn success(&self) -> Result<(), Error> {
        record_upload_success(&mut *self.lock()?);
        Ok(())
    }
}

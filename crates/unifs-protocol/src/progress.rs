use unifs_types::Timestamp;

use crate::dto::Progress;
use crate::error::ProtocolError;

const MAX_EVENTS_PER_SECOND: u32 = 1000;
const MILLIS_PER_SECOND: u64 = 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgressCoalescer {
    max_events_per_second: u32,
    min_interval_ms: u64,
    last_emitted_ms: Option<i64>,
}

impl ProgressCoalescer {
    pub fn new(max_events_per_second: u32) -> Result<Self, ProtocolError> {
        if !(1..=MAX_EVENTS_PER_SECOND).contains(&max_events_per_second) {
            return Err(ProtocolError::InvalidProgressRate);
        }
        Ok(Self {
            max_events_per_second,
            min_interval_ms: MILLIS_PER_SECOND / u64::from(max_events_per_second),
            last_emitted_ms: None,
        })
    }

    pub fn max_events_per_second(&self) -> u32 {
        self.max_events_per_second
    }

    pub fn min_interval_ms(&self) -> u64 {
        self.min_interval_ms
    }

    pub fn observe(&mut self, now: Timestamp, progress: Progress) -> Option<Progress> {
        if let Some(last) = self.last_emitted_ms {
            if now.unix_ms < last {
                return None;
            }
            let elapsed = now.unix_ms - last;
            if elapsed < i64::try_from(self.min_interval_ms).ok()? {
                return None;
            }
        }
        self.last_emitted_ms = Some(now.unix_ms);
        Some(progress)
    }

    pub fn reset(&mut self) {
        self.last_emitted_ms = None;
    }
}

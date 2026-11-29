use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

use support::{validate_timestamp, Clock};
use types::Timestamp;

#[derive(Clone)]
pub struct ManualClock {
    unix_ms: Arc<Mutex<i64>>,
}

impl ManualClock {
    fn lock(&self) -> Result<MutexGuard<'_, i64>, support::Error> {
        self.unix_ms.lock().map_err(|_| support::Error::invalid_timestamp())
    }
}

pub fn build_manual_clock(unix_ms: i64) -> Result<ManualClock, support::Error> {
    validate_timestamp(unix_ms)?;
    Ok(ManualClock { unix_ms: Arc::new(Mutex::new(unix_ms)) })
}

pub fn clock_set(clock: &ManualClock, unix_ms: i64) -> Result<(), support::Error> {
    validate_timestamp(unix_ms)?;
    *clock.lock()? = unix_ms;
    Ok(())
}

pub fn clock_advance(clock: &ManualClock, delta_ms: i64) -> Result<(), support::Error> {
    let mut current = clock.lock()?;
    let Some(sum) = current.checked_add(delta_ms) else {
        return Err(support::Error::invalid_timestamp());
    };
    validate_timestamp(sum)?;
    *current = sum;
    Ok(())
}

impl Clock for ManualClock {
    fn now(&self) -> Result<Timestamp, support::Error> {
        validate_timestamp(*self.lock()?)
    }
}

impl fmt::Debug for ManualClock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.lock() {
            Ok(guard) => write!(f, "ManualClock({guard})"),
            Err(_) => f.write_str("ManualClock(<poisoned>)"),
        }
    }
}

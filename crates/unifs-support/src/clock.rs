//! Injected clock port (specs/unifs-support.md §4.1).

use unifs_types::{Timestamp, ValidateShape};

use crate::error::Error;

/// UTC instant source; production adapters live in `unifs-app`.
pub trait Clock: Send + Sync {
    /// Current UTC time at millisecond precision, or a clock error if out of bounds.
    fn now(&self) -> Result<Timestamp, Error>;
}

/// Validates a timestamp against the supported UTC range and returns it.
pub fn validate_timestamp(unix_ms: i64) -> Result<Timestamp, Error> {
    let ts = Timestamp { unix_ms };
    ts.validate_shape().map_err(|_| Error::invalid_timestamp())?;
    Ok(ts)
}

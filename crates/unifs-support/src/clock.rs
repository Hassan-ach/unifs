use unifs_types::{Timestamp, ValidateShape};

use crate::error::Error;

pub trait Clock: Send + Sync {
    fn now(&self) -> Result<Timestamp, Error>;
}

pub fn validate_timestamp(unix_ms: i64) -> Result<Timestamp, Error> {
    let ts = Timestamp { unix_ms };
    ts.validate_shape().map_err(|_| Error::invalid_timestamp())?;
    Ok(ts)
}

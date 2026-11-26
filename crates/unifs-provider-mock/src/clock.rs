//! UTC stamp formatting from an injected clock (spec §5.3).

use time::{format_description::FormatItem, macros::format_description, OffsetDateTime};

use unifs_provider_api::{Clock, Error, ProviderTimestamp};

const STAMP_FORMAT: &[FormatItem<'static>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z");

/// Reads the injected clock and formats its millisecond count (spec §5.3).
pub(crate) fn stamp_from_clock(clock: &dyn Clock) -> Result<ProviderTimestamp, Error> {
    let now = clock.now().map_err(|_| Error::internal())?;
    stamp_from_millis(now.unix_ms)
}

pub(crate) fn stamp_from_millis(millis: i64) -> Result<ProviderTimestamp, Error> {
    let seconds = millis.div_euclid(1000);
    let millis_in_second = millis.rem_euclid(1000);
    let nanos =
        u32::try_from(millis_in_second).map_err(|_| Error::internal())?.saturating_mul(1_000_000);
    let instant = OffsetDateTime::from_unix_timestamp(seconds)
        .map_err(|_| Error::internal())?
        .replace_nanosecond(nanos)
        .map_err(|_| Error::internal())?;
    let text = instant.format(STAMP_FORMAT).map_err(|_| Error::internal())?;
    Ok(ProviderTimestamp::from_provider_string(text))
}

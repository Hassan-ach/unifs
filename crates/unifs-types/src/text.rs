//! UTF-8 text shape helpers (specs/unifs-types.md §5.1 NFC).

use crate::error::Error;

/// Returns true when `s` is already NFC-normalized.
#[must_use]
pub fn is_nfc_utf8(s: &str) -> bool {
    unicode_normalization::is_nfc(s)
}

/// Rejects text that is not NFC, using `types.validate.<record>.<field>`.
pub fn require_nfc(s: &str, record: &'static str, field: &'static str) -> Result<(), Error> {
    if is_nfc_utf8(s) {
        Ok(())
    } else {
        Err(Error::validate(record, field))
    }
}

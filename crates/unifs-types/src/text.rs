//! UTF-8 text shape helpers (specs/unifs-types.md §5.1 NFC).

use unicode_normalization::UnicodeNormalization;

use crate::error::Error;

/// Returns true when `s` is already NFC-normalized.
pub fn is_nfc_utf8(s: &str) -> bool {
    let nfc: String = s.chars().nfc().collect();
    s == nfc
}

pub fn require_nfc(s: &str, record: &'static str, field: &'static str) -> Result<(), Error> {
    if is_nfc_utf8(s) {
        Ok(())
    } else {
        Err(Error::validate(record, field))
    }
}

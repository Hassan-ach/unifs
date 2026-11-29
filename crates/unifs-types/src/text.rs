use unicode_normalization::UnicodeNormalization;

use crate::error::Error;

#[must_use]
pub fn is_nfc_utf8(s: &str) -> bool {
    unicode_normalization::is_nfc(s)
}

#[must_use]
pub fn normalize_nfc(s: &str) -> String {
    s.nfc().collect()
}

pub fn require_nfc(s: &str, record: &'static str, field: &'static str) -> Result<(), Error> {
    if is_nfc_utf8(s) {
        Ok(())
    } else {
        Err(Error::validate(record, field))
    }
}

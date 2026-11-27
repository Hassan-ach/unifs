use crate::error::Error;

#[must_use]
pub fn is_nfc_utf8(s: &str) -> bool {
    unicode_normalization::is_nfc(s)
}

pub fn require_nfc(s: &str, record: &'static str, field: &'static str) -> Result<(), Error> {
    if is_nfc_utf8(s) {
        Ok(())
    } else {
        Err(Error::validate(record, field))
    }
}

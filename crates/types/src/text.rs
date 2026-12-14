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

/// Unicode case fold followed by NFC normalization.
///
/// Rust's `str::to_casefold` is not stable, so the identifiers that
/// commonly break simple lowercase comparison (German sharp s and Greek
/// sigma) are folded explicitly before the rest is lowercased.
#[must_use]
pub fn casefold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            'ß' | 'ẞ' => out.push_str("ss"),
            'ς' | 'Σ' => out.push('σ'),
            _ => out.extend(ch.to_lowercase()),
        }
    }
    out
}

#[must_use]
pub fn casefold_nfc(s: &str) -> String {
    normalize_nfc(&casefold(s))
}

pub fn require_nfc(s: &str, record: &'static str, field: &'static str) -> Result<(), Error> {
    if is_nfc_utf8(s) {
        Ok(())
    } else {
        Err(Error::validate(record, field))
    }
}

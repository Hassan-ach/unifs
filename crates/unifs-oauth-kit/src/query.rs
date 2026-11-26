//! Form encoding of callback query names and values (specs/unifs-oauth-kit.md
//! §5.5, §5.6; RFC 6749 Appendix B).
//!
//! A `+` is a space. `%` followed by two hexadecimal digits is one byte. A
//! `%` not followed by two hexadecimal digits is malformed. The decoded
//! bytes must be valid UTF-8, otherwise the component is malformed.

use percent_encoding::percent_decode_str;

/// Marker for a component that failed the §5.6 rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MalformedComponent;

/// Decodes one form-encoded name or value (§5.6).
pub fn decode_form_component(input: &str) -> Result<String, MalformedComponent> {
    if !has_only_strict_escapes(input) {
        return Err(MalformedComponent);
    }
    // `+` means space; percent-decoding keeps a decoded `%2B` as a literal
    // `+`, so the two rules must not swap.
    let mut parts = Vec::new();
    for segment in input.split('+') {
        let decoded = percent_decode_str(segment).decode_utf8().map_err(|_| MalformedComponent)?;
        parts.push(decoded.into_owned());
    }
    Ok(parts.join(" "))
}

/// True when every `%` in the input starts a two-hex-digit escape (§5.6).
/// The percent-decoder alone is lenient, so the strictness lives here.
fn has_only_strict_escapes(input: &str) -> bool {
    let bytes = input.as_bytes();
    let mut byte_iter = bytes.iter().copied().peekable();
    while let Some(byte) = byte_iter.next() {
        if byte == b'%' {
            let high = byte_iter.next();
            let low = byte_iter.next();
            let strict = high.is_some_and(|b| b.is_ascii_hexdigit())
                && low.is_some_and(|b| b.is_ascii_hexdigit());
            if !strict {
                return false;
            }
        }
    }
    true
}

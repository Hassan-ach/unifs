//! Redirect path and redirect URI rules (specs/unifs-oauth-kit.md §4.3, §5.3).

use std::num::NonZeroU16;

use crate::error::Error;

/// Maximum redirect-path length, fixed by §5.3 as a security limit.
pub(crate) const PATH_MAX: usize = 128;

/// Checks the redirect-path shape (§5.3): 1 to 128 bytes, begins with `/`,
/// each byte is an ASCII letter, digit, `-`, `.`, `_`, `~`, or `/`.
pub fn validate_redirect_path(path: &str) -> Result<(), Error> {
    let bytes = path.as_bytes();
    if bytes.is_empty() || bytes.len() > PATH_MAX || !bytes.starts_with(b"/") {
        return Err(Error::redirect_path_invalid(bytes.len()));
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'/'))
    {
        return Err(Error::redirect_path_invalid(bytes.len()));
    }
    Ok(())
}

/// Builds the redirect URI: `http://127.0.0.1:` + decimal port + path (§5.3).
/// The host is always `127.0.0.1`; `localhost` is never produced. The port
/// is never 0 because the type cannot represent 0.
pub fn build_redirect_uri(port: NonZeroU16, redirect_path: &str) -> Result<String, Error> {
    validate_redirect_path(redirect_path)?;
    Ok(redirect_uri_text(port, redirect_path))
}

/// The one format of §5.3 for an already-validated path. Both
/// `build_redirect_uri` and the open session use it, so the text has a
/// single source of truth.
pub(crate) fn redirect_uri_text(port: NonZeroU16, redirect_path: &str) -> String {
    format!("http://127.0.0.1:{port}{redirect_path}")
}

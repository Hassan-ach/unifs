use std::num::NonZeroU16;

use crate::error::Error;
use crate::limits::REDIRECT_PATH_MAX_BYTES;

pub fn validate_redirect_path(path: &str) -> Result<(), Error> {
    let bytes = path.as_bytes();
    if bytes.is_empty() || bytes.len() > REDIRECT_PATH_MAX_BYTES || !bytes.starts_with(b"/") {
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

pub fn build_redirect_uri(port: NonZeroU16, redirect_path: &str) -> Result<String, Error> {
    validate_redirect_path(redirect_path)?;
    Ok(redirect_uri_text(port, redirect_path))
}

pub(crate) fn redirect_uri_text(port: NonZeroU16, redirect_path: &str) -> String {
    format!("http://127.0.0.1:{port}{redirect_path}")
}

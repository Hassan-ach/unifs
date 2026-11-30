use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;

#[must_use]
pub(crate) fn base64url_no_pad(input: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(input)
}

#[cfg(test)]
mod tests;

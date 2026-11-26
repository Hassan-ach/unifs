//! Base64url without padding (specs/unifs-oauth-kit.md §5.2).
//!
//! The URL-safe alphabet `A`–`Z`, `a`–`z`, `0`–`9`, `-`, `_`, without padding;
//! input of n bytes gives ceil(n × 8 / 6) characters.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;

/// Encodes bytes as base64url without padding (§5.2).
#[must_use]
pub fn base64url_no_pad(input: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(input)
}

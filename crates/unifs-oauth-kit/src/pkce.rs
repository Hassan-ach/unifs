//! PKCE verifier and challenge (specs/unifs-oauth-kit.md §4.1, §5.1, §5.2).

use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::base64url::base64url_no_pad;
use crate::error::{Error, ErrorDetail};
use crate::secret::SecretValue;

/// Number of random bytes behind one verifier or one state value (§5.1).
const RANDOM_BYTES: usize = 32;

/// Creates the PKCE verifier (secret) and its S256 challenge (public) from
/// the injected randomness (§4.1). The Rng advances by 32 bytes.
pub fn generate_pkce(rng: &mut impl unifs_support::Rng) -> Result<(SecretValue, String), Error> {
    // The raw entropy is wiped when this function returns (§9).
    let mut bytes = Zeroizing::new([0_u8; RANDOM_BYTES]);
    rng.fill_bytes(&mut bytes[..]).map_err(Error::from)?;
    // The verifier secret is the 43-character base64url text (§3, §5.1);
    // that text is what the provider sends in the token request and what
    // the S256 challenge digests. Base64url of 32 bytes is always 43 valid
    // characters, so no validation is needed here.
    let verifier_text = base64url_no_pad(&bytes[..]);
    let challenge = s256_of(&verifier_text);
    Ok((SecretValue::from_bytes(verifier_text.into_bytes()), challenge))
}

/// Length of the verifier and state text: ceil(32 × 8 / 6) = 43 (§5.1).
pub(crate) const TEXT_LEN: usize = 43;

/// Checks the verifier shape: 43 characters of the base64url alphabet (§5.1).
pub(crate) fn validate_verifier(verifier_text: &str) -> Result<(), Error> {
    if verifier_text.len() != TEXT_LEN {
        return Err(Error::pkce_verifier_invalid(ErrorDetail::Length, verifier_text.len()));
    }
    if !verifier_text.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_') {
        return Err(Error::pkce_verifier_invalid(ErrorDetail::Alphabet, verifier_text.len()));
    }
    Ok(())
}

/// S256 of the verifier's ASCII bytes: SHA-256, then base64url without
/// padding (§5.2, RFC 7636 section 4.2). Rejects a verifier that fails §5.1.
pub fn challenge_of(verifier_text: &str) -> Result<String, Error> {
    validate_verifier(verifier_text)?;
    Ok(s256_of(verifier_text))
}

/// The S256 transform of §5.2 on already-validated text.
fn s256_of(verifier_text: &str) -> String {
    base64url_no_pad(&Sha256::digest(verifier_text.as_bytes()))
}

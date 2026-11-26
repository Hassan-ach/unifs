//! PKCE verifier and challenge (specs/unifs-oauth-kit.md §4.1, §5.1, §5.2).

use sha2::{Digest, Sha256};

use crate::base64url::base64url_no_pad;
use crate::error::Error;
use crate::secret::SecretValue;

/// Number of random bytes behind one verifier or one state value (§5.1).
const RANDOM_BYTES: usize = 32;

/// Creates the PKCE verifier (secret) and its S256 challenge (public) from
/// the injected randomness (§4.1). The Rng advances by 32 bytes.
pub fn generate_pkce(rng: &mut impl unifs_support::Rng) -> Result<(SecretValue, String), Error> {
    let mut bytes = [0_u8; RANDOM_BYTES];
    rng.fill_bytes(&mut bytes).map_err(Error::from)?;
    // The verifier secret is the 43-character base64url text (§3, §5.1);
    // that text is what the provider sends in the token request and what
    // the S256 challenge digests.
    let verifier = SecretValue::from_bytes(base64url_no_pad(&bytes).into_bytes());
    let challenge = challenge_of_unchecked(verifier.bytes());
    Ok((verifier, challenge))
}

/// S256 of the verifier's ASCII bytes: SHA-256, then base64url without
/// padding (§5.2). The verifier text is already valid here.
pub(crate) fn challenge_of_unchecked(verifier_text: &[u8]) -> String {
    let digest = Sha256::digest(verifier_text);
    base64url_no_pad(&digest)
}

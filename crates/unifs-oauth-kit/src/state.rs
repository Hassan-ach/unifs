//! The `state` value and its constant-time comparison (specs/unifs-oauth-kit.md
//! §4.2, §5.1).

use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::limits::RANDOM_BYTES;
use crate::secret::SecretValue;

/// Creates the state value: 43 base64url characters from 32 random bytes
/// (§4.2). The Rng advances by 32 bytes.
pub fn generate_state(rng: &mut impl unifs_support::Rng) -> Result<SecretValue, crate::Error> {
    // The raw entropy is wiped when this function returns (§9).
    let mut bytes = Zeroizing::new([0_u8; RANDOM_BYTES]);
    rng.fill_bytes(&mut bytes[..]).map_err(crate::Error::from)?;
    Ok(SecretValue::from_bytes(crate::base64url::base64url_no_pad(&bytes[..]).into_bytes()))
}

/// Compares the expected and received state in constant time (§4.2). Values
/// of different length do not match; both values are fixed at 43 characters
/// on the success path, so the length rule reveals nothing secret. Empty
/// values never match (§11 item 6): the expected state is always generated.
#[must_use]
pub fn states_match(expected: &str, received: &str) -> bool {
    let expected = expected.as_bytes();
    let received = received.as_bytes();
    if expected.is_empty() || expected.len() != received.len() {
        return false;
    }
    expected.ct_eq(received).into()
}

use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::limits::RANDOM_BYTES;
use crate::secret::SecretValue;

pub fn generate_state(rng: &mut impl unifs_support::Rng) -> Result<SecretValue, crate::Error> {
    let mut bytes = Zeroizing::new([0_u8; RANDOM_BYTES]);
    rng.fill_bytes(&mut bytes[..]).map_err(crate::Error::from)?;
    Ok(SecretValue::from_bytes(crate::base64url::base64url_no_pad(&bytes[..]).into_bytes()))
}

#[must_use]
pub fn states_match(expected: &str, received: &str) -> bool {
    let expected = expected.as_bytes();
    let received = received.as_bytes();
    if expected.is_empty() || expected.len() != received.len() {
        return false;
    }
    expected.ct_eq(received).into()
}

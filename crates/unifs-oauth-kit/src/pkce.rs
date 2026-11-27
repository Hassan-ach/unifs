use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::base64url::base64url_no_pad;
use crate::error::{Error, ErrorDetail};
use crate::limits::RANDOM_BYTES;
use crate::secret::SecretValue;

pub fn generate_pkce(rng: &mut impl unifs_support::Rng) -> Result<(SecretValue, String), Error> {
    let mut bytes = Zeroizing::new([0_u8; RANDOM_BYTES]);
    rng.fill_bytes(&mut bytes[..]).map_err(Error::from)?;

    let verifier_text = base64url_no_pad(&bytes[..]);
    let challenge = s256_of(&verifier_text);
    Ok((SecretValue::from_bytes(verifier_text.into_bytes()), challenge))
}

pub(crate) const TEXT_LEN: usize = 43;

pub(crate) fn validate_verifier(verifier_text: &str) -> Result<(), Error> {
    if verifier_text.len() != TEXT_LEN {
        return Err(Error::pkce_verifier_invalid(ErrorDetail::Length, verifier_text.len()));
    }
    if !verifier_text.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_') {
        return Err(Error::pkce_verifier_invalid(ErrorDetail::Alphabet, verifier_text.len()));
    }
    Ok(())
}

pub fn challenge_of(verifier_text: &str) -> Result<String, Error> {
    validate_verifier(verifier_text)?;
    Ok(s256_of(verifier_text))
}

fn s256_of(verifier_text: &str) -> String {
    base64url_no_pad(&Sha256::digest(verifier_text.as_bytes()))
}

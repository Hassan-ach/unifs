use unifs_support::Rng;
use zeroize::Zeroizing;

use crate::aead;
use crate::error::Error;
use crate::key_schedule::derive_recovery_copy_key;
use crate::keys::{decode_lists, encode_lists, EnvelopeKeys, MAX_KEY_BODY_BYTES};
use crate::recovery::RecoveryKey;

const MAGIC: &[u8; 4] = b"UNFR";
const FORMAT_VERSION: u16 = 1;
const HEADER_LEN: usize = 30;
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;

pub const RECOVERY_COPY_MAGIC: &[u8; 4] = MAGIC;
pub const RECOVERY_COPY_HEADER_LEN: usize = HEADER_LEN;
pub const RECOVERY_COPY_NONCE_LEN: usize = NONCE_LEN;
pub const MAX_RECOVERY_COPY_BODY_BYTES: usize = MAX_KEY_BODY_BYTES;

pub fn seal_recovery_copy(
    keys: &EnvelopeKeys,
    recovery: &RecoveryKey,
    rng: &mut impl Rng,
) -> Result<Vec<u8>, Error> {
    let mut nonce = [0u8; NONCE_LEN];
    rng.fill_bytes(&mut nonce)?;
    let mut header = Vec::with_capacity(HEADER_LEN);
    header.extend_from_slice(MAGIC);
    header.extend_from_slice(&FORMAT_VERSION.to_be_bytes());
    header.extend_from_slice(&nonce);
    let header: [u8; HEADER_LEN] = header.try_into().map_err(|_| Error::Truncated)?;
    let key = derive_recovery_copy_key(recovery)?;
    let body = Zeroizing::new(encode_lists(keys)?);
    let ciphertext = aead::seal(&key, &nonce, &header, &body)?;
    let mut object = Vec::with_capacity(HEADER_LEN + ciphertext.len());
    object.extend_from_slice(&header);
    object.extend_from_slice(&ciphertext);
    Ok(object)
}

pub fn open_recovery_copy(object: &[u8], recovery: &RecoveryKey) -> Result<EnvelopeKeys, Error> {
    if object.len() < HEADER_LEN {
        return Err(Error::Truncated);
    }
    let magic = object.get(..4).ok_or(Error::Truncated)?;
    if magic != MAGIC {
        return Err(Error::Magic);
    }
    let version_bytes = object.get(4..6).ok_or(Error::Truncated)?;
    let version = u16::from_be_bytes(version_bytes.try_into().map_err(|_| Error::Truncated)?);
    if version != FORMAT_VERSION {
        return Err(Error::FormatVersion);
    }
    let nonce: [u8; NONCE_LEN] = object
        .get(6..HEADER_LEN)
        .ok_or(Error::Truncated)?
        .try_into()
        .map_err(|_| Error::Truncated)?;
    let ciphertext = object.get(HEADER_LEN..).ok_or(Error::Truncated)?;
    if ciphertext.len() < TAG_LEN {
        return Err(Error::Truncated);
    }
    if ciphertext.len() > MAX_RECOVERY_COPY_BODY_BYTES {
        return Err(Error::BodyTooLarge);
    }
    let header = object.get(..HEADER_LEN).ok_or(Error::Truncated)?;
    let key = derive_recovery_copy_key(recovery)?;
    let body = Zeroizing::new(aead::open(&key, &nonce, header, ciphertext)?);
    decode_lists(&body)
}

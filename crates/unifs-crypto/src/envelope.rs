use core::fmt;

use unifs_support::Rng;
use unifs_types::EnvelopeRevision;
use zeroize::Zeroizing;

use crate::aead;
use crate::error::Error;
use crate::key_schedule::{
    derive_envelope_key, validate_argon2_policy, Argon2Limits, Argon2Policy,
};
use crate::keys::{decode_lists, encode_lists, EnvelopeKeys, MAX_KEY_BODY_BYTES};

const MAGIC: &[u8; 4] = b"UNFE";
const FORMAT_VERSION: u16 = 1;
const KDF_ARGON2ID: u8 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;

pub const ENVELOPE_MAGIC: &[u8; 4] = MAGIC;
pub const ENVELOPE_HEADER_LEN: usize = 67;
pub const ENVELOPE_SALT_LEN: usize = SALT_LEN;
pub const ENVELOPE_NONCE_LEN: usize = NONCE_LEN;
pub const MAX_ENVELOPE_BODY_BYTES: usize = MAX_KEY_BODY_BYTES;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvelopeHeader {
    revision: EnvelopeRevision,
    policy: Argon2Policy,
    salt: [u8; SALT_LEN],
    nonce: [u8; NONCE_LEN],
}

pub struct OpenedEnvelope {
    revision: EnvelopeRevision,
    keys: EnvelopeKeys,
}

impl EnvelopeHeader {
    #[must_use]
    pub fn revision(&self) -> EnvelopeRevision {
        self.revision
    }

    #[must_use]
    pub fn policy(&self) -> Argon2Policy {
        self.policy
    }

    #[must_use]
    pub fn salt(&self) -> &[u8; SALT_LEN] {
        &self.salt
    }

    #[must_use]
    pub fn nonce(&self) -> &[u8; NONCE_LEN] {
        &self.nonce
    }
}

impl fmt::Debug for OpenedEnvelope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenedEnvelope")
            .field("revision", &self.revision)
            .field("keys", &self.keys)
            .finish()
    }
}

impl OpenedEnvelope {
    #[must_use]
    pub fn revision(&self) -> EnvelopeRevision {
        self.revision
    }

    #[must_use]
    pub fn keys(&self) -> &EnvelopeKeys {
        &self.keys
    }

    #[must_use]
    pub fn into_keys(self) -> EnvelopeKeys {
        self.keys
    }
}

pub fn seal_envelope(
    password: &[u8],
    revision: EnvelopeRevision,
    keys: &EnvelopeKeys,
    policy: &Argon2Policy,
    limits: &Argon2Limits,
    rng: &mut impl Rng,
) -> Result<Vec<u8>, Error> {
    validate_argon2_policy(policy, limits)?;
    let mut salt = [0u8; SALT_LEN];
    rng.fill_bytes(&mut salt)?;
    let mut nonce = [0u8; NONCE_LEN];
    rng.fill_bytes(&mut nonce)?;
    let header = encode_header(revision, policy, &salt, &nonce)?;
    let key = derive_envelope_key(password, &salt, policy, limits)?;
    let body = Zeroizing::new(encode_lists(keys)?);
    let ciphertext = aead::seal(&key, &nonce, &header, &body)?;
    let mut object = Vec::with_capacity(header.len() + ciphertext.len());
    object.extend_from_slice(&header);
    object.extend_from_slice(&ciphertext);
    Ok(object)
}

pub fn open_envelope(
    password: &[u8],
    object: &[u8],
    limits: &Argon2Limits,
) -> Result<OpenedEnvelope, Error> {
    let header = open_envelope_header(object)?;
    let ciphertext = object.get(ENVELOPE_HEADER_LEN..).ok_or(Error::Truncated)?;
    if ciphertext.len() < TAG_LEN {
        return Err(Error::Truncated);
    }
    if ciphertext.len() > MAX_ENVELOPE_BODY_BYTES {
        return Err(Error::BodyTooLarge);
    }
    let header_bytes = object.get(..ENVELOPE_HEADER_LEN).ok_or(Error::Truncated)?;
    let key = derive_envelope_key(password, &header.salt, &header.policy, limits)?;
    let body = Zeroizing::new(aead::open(&key, &header.nonce, header_bytes, ciphertext)?);
    let keys = decode_lists(&body)?;
    Ok(OpenedEnvelope { revision: header.revision, keys })
}

pub fn open_envelope_header(object: &[u8]) -> Result<EnvelopeHeader, Error> {
    if object.len() < ENVELOPE_HEADER_LEN {
        return Err(Error::Truncated);
    }
    let magic = take::<4>(object, 0)?;
    if &magic != MAGIC {
        return Err(Error::Magic);
    }
    let version = u16::from_be_bytes(take::<2>(object, 4)?);
    if version != FORMAT_VERSION {
        return Err(Error::FormatVersion);
    }
    let revision = EnvelopeRevision(u64::from_be_bytes(take::<8>(object, 6)?));
    let kdf_id = take::<1>(object, 14)?[0];
    if kdf_id != KDF_ARGON2ID {
        return Err(Error::KdfId);
    }
    let memory_kib = u32::from_be_bytes(take::<4>(object, 15)?);
    let iterations = u32::from_be_bytes(take::<4>(object, 19)?);
    let parallelism = u32::from_be_bytes(take::<4>(object, 23)?);
    let salt = take::<SALT_LEN>(object, 27)?;
    let nonce = take::<NONCE_LEN>(object, 43)?;
    Ok(EnvelopeHeader {
        revision,
        policy: Argon2Policy::new(memory_kib, iterations, parallelism),
        salt,
        nonce,
    })
}

fn encode_header(
    revision: EnvelopeRevision,
    policy: &Argon2Policy,
    salt: &[u8; SALT_LEN],
    nonce: &[u8; NONCE_LEN],
) -> Result<[u8; ENVELOPE_HEADER_LEN], Error> {
    let mut header = Vec::with_capacity(ENVELOPE_HEADER_LEN);
    header.extend_from_slice(MAGIC);
    header.extend_from_slice(&FORMAT_VERSION.to_be_bytes());
    header.extend_from_slice(&revision.0.to_be_bytes());
    header.extend_from_slice(&[KDF_ARGON2ID]);
    header.extend_from_slice(&policy.memory_kib().to_be_bytes());
    header.extend_from_slice(&policy.iterations().to_be_bytes());
    header.extend_from_slice(&policy.parallelism().to_be_bytes());
    header.extend_from_slice(salt);
    header.extend_from_slice(nonce);
    header.try_into().map_err(|_| Error::Truncated)
}

fn take<const N: usize>(bytes: &[u8], offset: usize) -> Result<[u8; N], Error> {
    let slice = bytes
        .get(offset..offset.checked_add(N).ok_or(Error::Truncated)?)
        .ok_or(Error::Truncated)?;
    slice.try_into().map_err(|_| Error::Truncated)
}

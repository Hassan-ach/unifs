use argon2::{Algorithm, Argon2, Params, Version};
use hkdf::Hkdf;
use sha2::Sha256;
use unifs_support::{argon2_bounds, AppConfig, BoundedU32};
use unifs_types::{FileId, KeyVersion, LookupId};
use zeroize::Zeroizing;

use crate::error::Error;
use crate::recovery::RecoveryKey;
use crate::secret::SecretKey;

const ENVELOPE_LABEL: &[u8] = b"unifs/envelope/v1";
const RECOVERY_LOOKUP_LABEL: &[u8] = b"unifs/recovery/lookup/v1";
const RECOVERY_COPY_LABEL: &[u8] = b"unifs/recovery/enc/v1";
const FILE_LABEL: &[u8] = b"unifs/file/v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Argon2Policy {
    memory_kib: u32,
    iterations: u32,
    parallelism: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Argon2Limits {
    memory: BoundedU32,
    iterations: BoundedU32,
    parallelism: BoundedU32,
}

impl Argon2Policy {
    #[must_use]
    pub fn new(memory_kib: u32, iterations: u32, parallelism: u32) -> Self {
        Self { memory_kib, iterations, parallelism }
    }

    #[must_use]
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            memory_kib: config.argon2_memory_kib(),
            iterations: config.argon2_iterations(),
            parallelism: config.argon2_parallelism(),
        }
    }

    #[must_use]
    pub fn memory_kib(&self) -> u32 {
        self.memory_kib
    }

    #[must_use]
    pub fn iterations(&self) -> u32 {
        self.iterations
    }

    #[must_use]
    pub fn parallelism(&self) -> u32 {
        self.parallelism
    }
}

impl Argon2Limits {
    #[must_use]
    pub fn from_config(config: &AppConfig) -> Self {
        let (memory, iterations, parallelism) = argon2_bounds(config);
        Self { memory, iterations, parallelism }
    }

    #[must_use]
    pub fn memory(&self) -> &BoundedU32 {
        &self.memory
    }

    #[must_use]
    pub fn iterations(&self) -> &BoundedU32 {
        &self.iterations
    }

    #[must_use]
    pub fn parallelism(&self) -> &BoundedU32 {
        &self.parallelism
    }
}

pub fn validate_argon2_policy(policy: &Argon2Policy, limits: &Argon2Limits) -> Result<(), Error> {
    let in_range = |value: u32, bound: &BoundedU32| value >= bound.min() && value <= bound.max();
    if in_range(policy.memory_kib, &limits.memory)
        && in_range(policy.iterations, &limits.iterations)
        && in_range(policy.parallelism, &limits.parallelism)
    {
        Ok(())
    } else {
        Err(Error::KdfBounds)
    }
}

pub fn derive_envelope_key(
    password: &[u8],
    salt: &[u8; 16],
    policy: &Argon2Policy,
    limits: &Argon2Limits,
) -> Result<SecretKey, Error> {
    validate_argon2_policy(policy, limits)?;
    let params = Params::new(policy.memory_kib, policy.iterations, policy.parallelism, Some(32))
        .map_err(|_| Error::KdfBounds)?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut tag = Zeroizing::new([0u8; 32]);
    argon.hash_password_into(password, salt, &mut tag[..]).map_err(|_| Error::KdfBounds)?;
    hkdf32(&tag[..], ENVELOPE_LABEL)
}

pub fn derive_recovery_lookup(key: &RecoveryKey) -> Result<LookupId, Error> {
    let hkdf = Hkdf::<Sha256>::new(None, key.secret());
    let mut output = Zeroizing::new([0u8; 16]);
    hkdf.expand(RECOVERY_LOOKUP_LABEL, &mut output[..]).map_err(|_| Error::Derivation)?;
    Ok(LookupId::from_bytes(*output))
}

pub fn derive_recovery_copy_key(key: &RecoveryKey) -> Result<SecretKey, Error> {
    hkdf32(key.secret(), RECOVERY_COPY_LABEL)
}

pub fn derive_file_key(
    file_key: &SecretKey,
    file_id: &FileId,
    version: KeyVersion,
) -> Result<SecretKey, Error> {
    if version.0 == 0 {
        return Err(Error::KeyVersion);
    }
    let mut info = Vec::with_capacity(FILE_LABEL.len() + 4);
    info.extend_from_slice(FILE_LABEL);
    info.extend_from_slice(&version.0.to_be_bytes());
    hkdf32_with_salt(file_key.expose(), &file_id.wire_bytes(), &info)
}

fn hkdf32(ikm: &[u8], info: &[u8]) -> Result<SecretKey, Error> {
    hkdf32_with_salt(ikm, &[0u8; 32], info)
}

fn hkdf32_with_salt(ikm: &[u8], salt: &[u8], info: &[u8]) -> Result<SecretKey, Error> {
    let hkdf = Hkdf::<Sha256>::new(Some(salt), ikm);
    let mut output = Zeroizing::new([0u8; 32]);
    hkdf.expand(info, &mut output[..]).map_err(|_| Error::Derivation)?;
    Ok(SecretKey::from_bytes(*output))
}

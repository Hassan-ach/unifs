#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod aead;
mod envelope;
mod error;
mod key_schedule;
mod keys;
mod recovery;
mod secret;

pub use envelope::{
    open_envelope, open_envelope_header, seal_envelope, EnvelopeHeader, OpenedEnvelope,
    ENVELOPE_HEADER_LEN, ENVELOPE_MAGIC, ENVELOPE_NONCE_LEN, ENVELOPE_SALT_LEN,
    MAX_ENVELOPE_BODY_BYTES,
};
pub use error::Error;
pub use key_schedule::{
    derive_envelope_key, derive_file_key, derive_recovery_copy_key, derive_recovery_lookup,
    validate_argon2_policy, Argon2Limits, Argon2Policy,
};
pub use keys::{
    decode_keys_blob, encode_keys_blob, EnvelopeKeys, KeyPurpose, VersionedKey, MAX_KEY_BODY_BYTES,
};
pub use recovery::{
    recovery_checksum, RecoveryKey, RECOVERY_PAYLOAD_LEN, RECOVERY_SYMBOL_COUNT, RECOVERY_TEXT_LEN,
};
pub use secret::{SecretBytes, SecretKey};

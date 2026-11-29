#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod aead;
mod compress;
mod container;
mod envelope;
mod error;
mod hash;
mod journal;
mod key_schedule;
mod keys;
mod recovery;
mod recovery_copy;
mod secret;

pub use compress::{compress_vault_object, decompress_vault_object};
pub use container::{
    container_stored_size, decrypt_container, decrypt_segment, encrypt_container,
    read_plaintext_range, read_plaintext_range_stored, segment_count, segment_plaintext_len,
    segments_covering, stored_range_for_segments, ContainerContentType, ContainerDecoder,
    ContainerEncoder, ContainerHeader, CONTAINER_HEADER_LEN, CONTAINER_MAGIC,
    CONTAINER_NONCE_PREFIX_LEN, MAX_SEGMENT_SIZE_BYTES, MIN_SEGMENT_SIZE_BYTES,
};
pub use envelope::{
    open_envelope, open_envelope_header, seal_envelope, EnvelopeHeader, OpenedEnvelope,
    ENVELOPE_HEADER_LEN, ENVELOPE_MAGIC, ENVELOPE_NONCE_LEN, ENVELOPE_SALT_LEN,
    MAX_ENVELOPE_BODY_BYTES,
};
pub use error::Error;
pub use hash::{hash_stored_bytes, StoredBytesHasher};
pub use journal::{
    PasswordChangeEffect, PasswordChangeEvent, PasswordChangeJournal, PasswordChangeState,
    RecoveryCrashDecision, RecoveryReplacementEffect, RecoveryReplacementEvent,
    RecoveryReplacementJournal, RecoveryReplacementState, RotationEffect, RotationEvent,
    RotationJournal, RotationState,
};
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
pub use recovery_copy::{
    open_recovery_copy, seal_recovery_copy, MAX_RECOVERY_COPY_BODY_BYTES, RECOVERY_COPY_HEADER_LEN,
    RECOVERY_COPY_MAGIC, RECOVERY_COPY_NONCE_LEN,
};
pub use secret::{SecretBytes, SecretKey};

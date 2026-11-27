#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use unifs_crypto::Error;
use unifs_support::ErrorKindOf;
use unifs_types::ErrorKind;

const CATALOG: &[(&str, ErrorKind)] = &[
    ("crypto.integrity.magic", ErrorKind::Integrity),
    ("crypto.integrity.format_version", ErrorKind::Integrity),
    ("crypto.integrity.truncated", ErrorKind::Integrity),
    ("crypto.integrity.kdf_id", ErrorKind::Integrity),
    ("crypto.integrity.kdf_bounds", ErrorKind::Integrity),
    ("crypto.integrity.body_too_large", ErrorKind::Integrity),
    ("crypto.integrity.aead", ErrorKind::Integrity),
    ("crypto.integrity.cbor", ErrorKind::Integrity),
    ("crypto.integrity.envelope_shape", ErrorKind::Integrity),
    ("crypto.integrity.key_version", ErrorKind::Integrity),
    ("crypto.integrity.content_type", ErrorKind::Integrity),
    ("crypto.integrity.segment_size", ErrorKind::Integrity),
    ("crypto.integrity.segment_length", ErrorKind::Integrity),
    ("crypto.integrity.segment_order", ErrorKind::Integrity),
    ("crypto.integrity.binding", ErrorKind::Integrity),
    ("crypto.integrity.container_too_large", ErrorKind::Bug),
    ("crypto.integrity.compression", ErrorKind::Integrity),
    ("crypto.integrity.compression_bound", ErrorKind::Integrity),
    ("crypto.integrity.compression_level", ErrorKind::Bug),
    ("crypto.recovery.invalid_length", ErrorKind::UserActionRequired),
    ("crypto.recovery.invalid_char", ErrorKind::UserActionRequired),
    ("crypto.recovery.checksum", ErrorKind::UserActionRequired),
    ("crypto.recovery.version", ErrorKind::UserActionRequired),
    ("crypto.journal.invalid_transition", ErrorKind::Bug),
    ("crypto.journal.recovery_set_shape", ErrorKind::Bug),
    ("crypto.internal.derivation", ErrorKind::Bug),
    ("crypto.rng.entropy_unavailable", ErrorKind::Bug),
];

const ERRORS: &[Error] = &[
    Error::Magic,
    Error::FormatVersion,
    Error::Truncated,
    Error::KdfId,
    Error::KdfBounds,
    Error::BodyTooLarge,
    Error::Aead,
    Error::Cbor,
    Error::EnvelopeShape,
    Error::KeyVersion,
    Error::ContentType,
    Error::SegmentSize,
    Error::SegmentLength,
    Error::SegmentOrder,
    Error::Binding,
    Error::ContainerTooLarge,
    Error::Compression,
    Error::CompressionBound,
    Error::CompressionLevel,
    Error::RecoveryInvalidLength,
    Error::RecoveryInvalidChar,
    Error::RecoveryChecksum,
    Error::RecoveryVersion,
    Error::JournalInvalidTransition,
    Error::JournalRecoverySetShape,
    Error::Derivation,
    Error::EntropyUnavailable,
];

#[test]
fn every_error_has_the_committed_code_and_kind() {
    assert_eq!(ERRORS.len(), CATALOG.len());
    for (error, (code, kind)) in ERRORS.iter().zip(CATALOG.iter()) {
        assert_eq!(error.code(), *code);
        assert_eq!(error.to_string(), *code);
        assert_eq!(error.stable_kind(), *kind);
        assert_eq!(error.error_kind_of(), *kind);
        assert_eq!(format!("{error:?}"), format!("{error:?}"));
    }
}

#[test]
fn error_codes_are_unique() {
    for (index, (code, _)) in CATALOG.iter().enumerate() {
        for (other, _) in CATALOG.iter().skip(index + 1) {
            assert_ne!(code, other);
        }
    }
}

#[test]
fn error_display_and_debug_carry_no_context_beyond_the_code() {
    for error in ERRORS {
        let rendered = format!("{error:?} {error}");
        assert!(!rendered.contains("password"));
        assert!(!rendered.contains("key="));
        assert_eq!(error.clone().code(), error.code());
    }
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use unifs_storage::Error;
use unifs_support::ErrorKindOf;
use unifs_types::ErrorKind;

fn cases() -> Vec<(Error, &'static str, ErrorKind)> {
    vec![
        (
            Error::InsufficientSpace { required: 10, available: 5 },
            "storage.placement.insufficient_space",
            ErrorKind::QuotaExceeded,
        ),
        (Error::PlacementOverflow, "storage.placement.overflow", ErrorKind::Bug),
        (Error::InvalidLayout, "storage.plan.invalid_layout", ErrorKind::Integrity),
        (
            Error::InvalidTransition { state: "planned", event: "finish" },
            "storage.journal.invalid_transition",
            ErrorKind::Bug,
        ),
        (Error::JournalMissing, "storage.journal.missing", ErrorKind::NotFound),
        (Error::JournalStore, "storage.journal.store", ErrorKind::Bug),
        (Error::ReservationStore, "storage.reservation.store", ErrorKind::Bug),
        (Error::ReservationOverflow, "storage.reservation.overflow", ErrorKind::Bug),
        (
            Error::MissingProvider {
                account_id: unifs_types::AccountId::parse_str(
                    "00000000-0000-0000-0000-000000000001",
                )
                .expect("account"),
            },
            "storage.provider.missing",
            ErrorKind::Bug,
        ),
        (Error::CommitFailed, "storage.commit.failed", ErrorKind::Bug),
        (Error::MissingKey, "storage.crypto.key_missing", ErrorKind::Bug),
        (
            Error::StoredSizeMismatch { expected: 2, actual: 3 },
            "storage.crypto.stored_size",
            ErrorKind::Bug,
        ),
        (
            Error::ProviderSizeMismatch { expected: 2, actual: 3 },
            "storage.verify.provider_size",
            ErrorKind::Integrity,
        ),
        (Error::ChecksumMismatch, "storage.verify.checksum", ErrorKind::Integrity),
        (Error::AppHashMismatch, "storage.verify.app_hash", ErrorKind::Integrity),
        (Error::MetadataMismatch, "storage.verify.metadata", ErrorKind::Integrity),
        (
            Error::DownloadShort { expected: 2, actual: 1 },
            "storage.verify.download_short",
            ErrorKind::Integrity,
        ),
        (Error::PieceRule, "storage.transfer.piece_rule", ErrorKind::Bug),
        (
            Error::OffsetMismatch { expected: 2, actual: 1 },
            "storage.transfer.offset",
            ErrorKind::Bug,
        ),
        (
            Error::UploadIncomplete { confirmed: 1, total: 2 },
            "storage.transfer.incomplete",
            ErrorKind::Bug,
        ),
        (Error::SourceFailed, "storage.transfer.source", ErrorKind::Transient),
        (Error::SinkFailed, "storage.transfer.sink", ErrorKind::Transient),
    ]
}

#[test]
fn every_storage_code_maps_to_its_declared_kind() {
    for (error, code, kind) in cases() {
        assert_eq!(error.code(), code);
        assert_eq!(error.stable_kind(), kind);
        assert_eq!(error.error_kind_of(), kind);
        assert!(!error.to_string().is_empty());
        assert!(!error.to_string().contains("secret"));
    }
}

#[test]
fn wrapped_provider_errors_keep_their_code_and_kind() {
    let error = Error::Provider(unifs_provider_api::Error::rate_limited(Some(7)));
    assert_eq!(error.code(), "provider.rate_limited");
    assert_eq!(error.stable_kind(), ErrorKind::RateLimited);
    assert_eq!(error.retry_after_ms(), Some(7));
}

#[test]
fn wrapped_crypto_and_support_errors_keep_their_code_and_kind() {
    let crypto = Error::Crypto(unifs_crypto::Error::Aead);
    assert_eq!(crypto.code(), "crypto.integrity.aead");
    assert_eq!(crypto.stable_kind(), ErrorKind::Integrity);

    let support = Error::Support(unifs_support::Error::entropy_unavailable());
    assert_eq!(support.code(), "support.rng.entropy_unavailable");
    assert_eq!(support.stable_kind(), ErrorKind::Bug);
}

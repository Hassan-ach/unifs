#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use unifs_credstore::{Error, ErrorDetail};
use unifs_types::ErrorKind;

#[derive(Debug)]
struct CatalogRow {
    error: Error,
    code: &'static str,
    kind: ErrorKind,
    detail: ErrorDetail,
}

fn catalog() -> Vec<CatalogRow> {
    vec![
        CatalogRow {
            error: Error::unavailable(),
            code: "credstore.unavailable",
            kind: ErrorKind::UserActionRequired,
            detail: ErrorDetail::Unavailable,
        },
        CatalogRow {
            error: Error::payload_too_large(4097, 4096),
            code: "credstore.payload.too_large",
            kind: ErrorKind::Bug,
            detail: ErrorDetail::PayloadTooLarge,
        },
        CatalogRow {
            error: Error::entry_corrupt(),
            code: "credstore.entry.corrupt",
            kind: ErrorKind::Integrity,
            detail: ErrorDetail::EntryCorrupt,
        },
        CatalogRow {
            error: Error::operation_failed(),
            code: "credstore.operation.failed",
            kind: ErrorKind::Transient,
            detail: ErrorDetail::OperationFailed,
        },
        CatalogRow {
            error: Error::internal_lock(),
            code: "credstore.internal.lock",
            kind: ErrorKind::Bug,
            detail: ErrorDetail::InternalLock,
        },
    ]
}

#[test]
fn codes_and_kinds_match_the_catalog() {
    for row in catalog() {
        assert_eq!(row.error.code(), row.code);
        assert_eq!(row.error.kind(), row.kind);
        assert_eq!(row.error.detail(), row.detail);
    }
}

#[test]
fn display_is_the_stable_code_only() {
    for row in catalog() {
        assert_eq!(row.error.to_string(), row.code);
        let debug = format!("{:?}", row.error);
        assert!(debug.contains(row.code), "{debug}");
        assert!(debug.contains("kind"), "{debug}");
    }
}

#[test]
fn size_context_is_numeric_only() {
    let error = Error::payload_too_large(5000, 4096);
    assert_eq!(error.actual(), Some(5000));
    assert_eq!(error.maximum(), Some(4096));
    assert!(!error.to_string().contains("5000"));
}

#[test]
fn non_size_errors_carry_no_context() {
    for error in [
        Error::unavailable(),
        Error::entry_corrupt(),
        Error::operation_failed(),
        Error::internal_lock(),
    ] {
        assert_eq!(error.actual(), None);
        assert_eq!(error.maximum(), None);
    }
}

#[test]
fn errors_are_comparable_and_cloneable() {
    assert_eq!(Error::unavailable(), Error::unavailable());
    assert_ne!(Error::unavailable(), Error::operation_failed());
    let cloned = Error::entry_corrupt().clone();
    assert_eq!(cloned, Error::entry_corrupt());
}

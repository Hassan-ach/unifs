#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::str::FromStr;

use crate::{CredentialSlot, Error, ErrorDetail};
use keyring::Error as BackendError;
use unifs_types::{AccountId, ErrorKind, VaultId};

use crate::keyring_store::{classify_error, entry_for, PROBE_KEY_USER};

fn vault_id(seed: u8) -> VaultId {
    VaultId::from_str(&format!("{seed:x}0000000-0000-4000-8000-000000000000")).unwrap()
}

fn account_id(seed: u8) -> AccountId {
    AccountId::from_str(&format!("{seed:x}0000000-0000-4000-8000-000000000000")).unwrap()
}

fn backend_failure() -> BackendError {
    BackendError::PlatformFailure(Box::new(std::io::Error::other("backend")))
}

fn access_failure() -> BackendError {
    BackendError::NoStorageAccess(Box::new(std::io::Error::other("locked")))
}

fn assert_equivalent(actual: &Error, expected: &Error) {
    assert_eq!(actual.code(), expected.code());
    assert_eq!(actual.kind(), expected.kind());
    assert_eq!(actual.detail(), expected.detail());
}

#[test]
fn missing_storage_access_is_unavailable() {
    let mapped = classify_error(&access_failure());
    assert_equivalent(&mapped, &Error::unavailable());
    assert_eq!(mapped.kind(), ErrorKind::UserActionRequired);
}

#[test]
fn a_platform_failure_is_transient() {
    let mapped = classify_error(&backend_failure());
    assert_equivalent(&mapped, &Error::operation_failed());
    assert_eq!(mapped.kind(), ErrorKind::Transient);
}

#[test]
fn undecodable_stored_bytes_are_corrupt() {
    assert_eq!(
        classify_error(&BackendError::BadEncoding(vec![0xff])).detail(),
        ErrorDetail::EntryCorrupt
    );
}

#[test]
fn an_ambiguous_match_is_corrupt() {
    assert_eq!(
        classify_error(&BackendError::Ambiguous(Vec::new())).detail(),
        ErrorDetail::EntryCorrupt
    );
}

#[test]
fn attribute_problems_are_operation_failures() {
    assert_eq!(
        classify_error(&BackendError::TooLong("user".into(), 10)).detail(),
        ErrorDetail::OperationFailed
    );
    assert_eq!(
        classify_error(&BackendError::Invalid("user".into(), "empty".into())).detail(),
        ErrorDetail::OperationFailed
    );
}

#[test]
fn an_unhandled_missing_entry_is_defensively_transient() {
    assert_eq!(classify_error(&BackendError::NoEntry).detail(), ErrorDetail::OperationFailed);
}

#[test]
fn product_slots_never_collide_with_the_probe_key() {
    let vault = CredentialSlot::vault_keys(vault_id(1));
    let oauth = CredentialSlot::oauth_account(vault_id(1), account_id(2));
    assert_eq!(PROBE_KEY_USER, "__probe__");
    assert_ne!(vault.logical_key(), format!("unifs/{PROBE_KEY_USER}"));
    assert_ne!(oauth.logical_key(), format!("unifs/{PROBE_KEY_USER}"));
}

#[test]
fn entries_are_addressable_without_touching_the_store() {
    assert!(entry_for(&CredentialSlot::vault_keys(vault_id(1))).is_ok());
    assert!(entry_for(&CredentialSlot::oauth_account(vault_id(1), account_id(2))).is_ok());
}

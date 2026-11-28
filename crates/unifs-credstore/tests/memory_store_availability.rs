#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::str::FromStr;

use unifs_credstore::{CredStore, CredentialSlot, MemoryCredStore, SecretBytes};
use unifs_types::{ErrorKind, VaultId};

fn slot(seed: u8) -> CredentialSlot {
    CredentialSlot::vault_keys(
        VaultId::from_str(&format!("{seed:x}0000000-0000-4000-8000-000000000000")).unwrap(),
    )
}

fn assert_unavailable(error: unifs_credstore::Error) {
    assert_eq!(error.code(), "credstore.unavailable");
    assert_eq!(error.kind(), ErrorKind::UserActionRequired);
}

#[test]
fn probe_reports_an_unavailable_store() {
    let store = MemoryCredStore::unavailable();
    assert_unavailable(store.probe().unwrap_err());
}

#[test]
fn store_reports_an_unavailable_store() {
    let store = MemoryCredStore::unavailable();
    assert_unavailable(store.store(&slot(1), &SecretBytes::new(vec![1])).unwrap_err());
}

#[test]
fn load_reports_an_unavailable_store() {
    let store = MemoryCredStore::unavailable();
    assert_unavailable(store.load(&slot(1)).unwrap_err());
}

#[test]
fn delete_reports_an_unavailable_store() {
    let store = MemoryCredStore::unavailable();
    assert_unavailable(store.delete(&slot(1)).unwrap_err());
}

#[test]
fn failed_calls_leave_no_entries_behind() {
    let store = MemoryCredStore::unavailable();
    assert!(store.store(&slot(1), &SecretBytes::new(vec![1])).is_err());
    assert!(store.load(&slot(1)).is_err());
    assert!(store.delete(&slot(1)).is_err());
}

#[test]
fn a_default_memory_store_is_available() {
    let store = MemoryCredStore::new();
    assert!(store.probe().is_ok());
}

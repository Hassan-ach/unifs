#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::str::FromStr;

use unifs_credstore::{
    CredStore, CredStoreOperation, CredentialSlot, Error, MemoryCredStore, SecretBytes,
};
use unifs_types::{ErrorKind, VaultId};

fn slot(seed: u8) -> CredentialSlot {
    CredentialSlot::vault_keys(
        VaultId::from_str(&format!("{seed:x}0000000-0000-4000-8000-000000000000")).unwrap(),
    )
}

fn value(byte: u8) -> SecretBytes {
    SecretBytes::new(vec![byte])
}

fn assert_operation_failed(error: Error) {
    assert_eq!(error.code(), "credstore.operation.failed");
    assert_eq!(error.kind(), ErrorKind::Transient);
}

#[test]
fn probe_fault_only_affects_probe() {
    let store = MemoryCredStore::new().with_fault(CredStoreOperation::Probe);
    assert_operation_failed(store.probe().unwrap_err());
    store.store(&slot(1), &value(1)).unwrap();
    assert!(store.load(&slot(1)).unwrap().is_some());
    store.delete(&slot(1)).unwrap();
}

#[test]
fn store_fault_only_affects_store() {
    let store = MemoryCredStore::new().with_fault(CredStoreOperation::Store);
    assert_operation_failed(store.store(&slot(1), &value(1)).unwrap_err());
    assert!(store.probe().is_ok());
    assert!(store.load(&slot(1)).unwrap().is_none());
    store.delete(&slot(1)).unwrap();
}

#[test]
fn load_fault_only_affects_load() {
    let store = MemoryCredStore::new().with_fault(CredStoreOperation::Load);
    store.store(&slot(1), &value(1)).unwrap();
    assert_operation_failed(store.load(&slot(1)).unwrap_err());
    assert!(store.probe().is_ok());
    store.delete(&slot(1)).unwrap();
}

#[test]
fn delete_fault_only_affects_delete() {
    let store = MemoryCredStore::new().with_fault(CredStoreOperation::Delete);
    store.store(&slot(1), &value(1)).unwrap();
    assert_operation_failed(store.delete(&slot(1)).unwrap_err());
    assert_eq!(store.load(&slot(1)).unwrap().unwrap().as_bytes(), &[1]);
}

#[test]
fn faults_can_be_combined() {
    let store = MemoryCredStore::new()
        .with_fault(CredStoreOperation::Store)
        .with_fault(CredStoreOperation::Load);
    assert_operation_failed(store.store(&slot(1), &value(1)).unwrap_err());
    assert_operation_failed(store.load(&slot(1)).unwrap_err());
    assert!(store.probe().is_ok());
    store.delete(&slot(1)).unwrap();
}

#[test]
fn an_unavailable_store_reports_unavailable_before_any_fault() {
    let store = MemoryCredStore::unavailable().with_fault(CredStoreOperation::Store);
    assert_eq!(store.store(&slot(1), &value(1)).unwrap_err().code(), "credstore.unavailable");
}

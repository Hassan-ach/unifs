#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::str::FromStr;

use unifs_credstore::{
    CredStore, CredentialSlot, ErrorDetail, MemoryCredStore, SecretBytes, MAX_SECRET_BYTES,
};
use unifs_types::{ErrorKind, VaultId};

fn slot(seed: u8) -> CredentialSlot {
    CredentialSlot::vault_keys(
        VaultId::from_str(&format!("{seed:x}0000000-0000-4000-8000-000000000000")).unwrap(),
    )
}

#[test]
fn maximum_sized_secret_is_accepted() {
    let store = MemoryCredStore::new();
    let secret = SecretBytes::new(vec![0xab; MAX_SECRET_BYTES]);
    store.store(&slot(1), &secret).unwrap();
    assert_eq!(store.load(&slot(1)).unwrap().unwrap().len(), MAX_SECRET_BYTES);
}

#[test]
fn one_byte_over_the_maximum_is_rejected() {
    let store = MemoryCredStore::new();
    let secret = SecretBytes::new(vec![0xab; MAX_SECRET_BYTES + 1]);
    let error = store.store(&slot(1), &secret).unwrap_err();
    assert_eq!(error.code(), "credstore.payload.too_large");
    assert_eq!(error.kind(), ErrorKind::Bug);
    assert_eq!(error.detail(), ErrorDetail::PayloadTooLarge);
    assert_eq!(error.actual(), Some(MAX_SECRET_BYTES as u64 + 1));
    assert_eq!(error.maximum(), Some(MAX_SECRET_BYTES as u64));
    assert!(store.load(&slot(1)).unwrap().is_none());
}

#[test]
fn rejected_store_preserves_the_previous_value() {
    let store = MemoryCredStore::new();
    store.store(&slot(1), &SecretBytes::new(vec![1, 2, 3])).unwrap();
    let oversized = SecretBytes::new(vec![0xcd; MAX_SECRET_BYTES + 1]);
    assert!(store.store(&slot(1), &oversized).is_err());
    assert_eq!(store.load(&slot(1)).unwrap().unwrap().as_bytes(), &[1, 2, 3]);
}

#[test]
fn the_bound_is_4096_bytes() {
    assert_eq!(MAX_SECRET_BYTES, 4096);
}

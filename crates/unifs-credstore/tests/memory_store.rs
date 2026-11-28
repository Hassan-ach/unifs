#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::str::FromStr;

use unifs_credstore::{CredStore, CredentialSlot, MemoryCredStore, SecretBytes};
use unifs_types::{AccountId, VaultId};

fn vault_id(seed: u8) -> VaultId {
    VaultId::from_str(&format!("{seed:x}0000000-0000-4000-8000-000000000000")).unwrap()
}

fn account_id(seed: u8) -> AccountId {
    AccountId::from_str(&format!("{seed:x}0000000-0000-4000-8000-000000000000")).unwrap()
}

fn vault_keys(seed: u8) -> CredentialSlot {
    CredentialSlot::vault_keys(vault_id(seed))
}

fn oauth(seed: u8, account: u8) -> CredentialSlot {
    CredentialSlot::oauth_account(vault_id(seed), account_id(account))
}

#[test]
fn store_then_load_returns_the_same_bytes() {
    let store = MemoryCredStore::new();
    store.store(&vault_keys(1), &SecretBytes::new(vec![1, 2, 3, 4])).unwrap();
    let loaded = store.load(&vault_keys(1)).unwrap().unwrap();
    assert_eq!(loaded.as_bytes(), &[1, 2, 3, 4]);
}

#[test]
fn load_of_an_unwritten_slot_is_absent() {
    let store = MemoryCredStore::new();
    assert!(store.load(&vault_keys(1)).unwrap().is_none());
    assert!(store.load(&oauth(1, 2)).unwrap().is_none());
}

#[test]
fn overwrite_replaces_the_previous_value() {
    let store = MemoryCredStore::new();
    store.store(&vault_keys(1), &SecretBytes::new(vec![1])).unwrap();
    store.store(&vault_keys(1), &SecretBytes::new(vec![9, 8])).unwrap();
    assert_eq!(store.load(&vault_keys(1)).unwrap().unwrap().as_bytes(), &[9, 8]);
}

#[test]
fn loading_twice_does_not_consume_the_entry() {
    let store = MemoryCredStore::new();
    store.store(&vault_keys(1), &SecretBytes::new(vec![7])).unwrap();
    assert!(store.load(&vault_keys(1)).unwrap().is_some());
    assert!(store.load(&vault_keys(1)).unwrap().is_some());
}

#[test]
fn slots_are_independent() {
    let store = MemoryCredStore::new();
    store.store(&vault_keys(1), &SecretBytes::new(vec![1])).unwrap();
    store.store(&vault_keys(2), &SecretBytes::new(vec![2])).unwrap();
    store.store(&oauth(1, 3), &SecretBytes::new(vec![3])).unwrap();
    store.store(&oauth(1, 4), &SecretBytes::new(vec![4])).unwrap();

    assert_eq!(store.load(&vault_keys(1)).unwrap().unwrap().as_bytes(), &[1]);
    assert_eq!(store.load(&vault_keys(2)).unwrap().unwrap().as_bytes(), &[2]);
    assert_eq!(store.load(&oauth(1, 3)).unwrap().unwrap().as_bytes(), &[3]);
    assert_eq!(store.load(&oauth(1, 4)).unwrap().unwrap().as_bytes(), &[4]);
}

#[test]
fn empty_values_round_trip() {
    let store = MemoryCredStore::new();
    store.store(&vault_keys(1), &SecretBytes::new(Vec::new())).unwrap();
    let loaded = store.load(&vault_keys(1)).unwrap().unwrap();
    assert!(loaded.is_empty());
}

#[test]
fn probe_succeeds_for_a_reachable_memory_store() {
    let store = MemoryCredStore::new();
    assert!(store.probe().is_ok());
}

#[test]
fn store_accepts_a_shared_trait_object() {
    let store: std::sync::Arc<dyn CredStore> = std::sync::Arc::new(MemoryCredStore::new());
    let slot = vault_keys(1);
    store.store(&slot, &SecretBytes::new(vec![5])).unwrap();
    let loaded = store.load(&slot).unwrap().unwrap();
    assert_eq!(loaded.as_bytes(), &[5]);
}

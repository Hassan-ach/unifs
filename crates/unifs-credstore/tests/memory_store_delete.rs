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

fn stored(value: u8) -> SecretBytes {
    SecretBytes::new(vec![value])
}

#[test]
fn delete_removes_the_entry() {
    let store = MemoryCredStore::new();
    store.store(&vault_keys(1), &stored(1)).unwrap();
    store.delete(&vault_keys(1)).unwrap();
    assert!(store.load(&vault_keys(1)).unwrap().is_none());
}

#[test]
fn deleting_twice_succeeds() {
    let store = MemoryCredStore::new();
    store.store(&vault_keys(1), &stored(1)).unwrap();
    store.delete(&vault_keys(1)).unwrap();
    store.delete(&vault_keys(1)).unwrap();
}

#[test]
fn deleting_an_absent_slot_succeeds() {
    let store = MemoryCredStore::new();
    store.delete(&vault_keys(1)).unwrap();
    store.delete(&oauth(1, 2)).unwrap();
}

#[test]
fn delete_leaves_other_slots_untouched() {
    let store = MemoryCredStore::new();
    let kept_vault = vault_keys(1);
    let kept_oauth = oauth(1, 2);
    let removed = vault_keys(2);
    store.store(&kept_vault, &stored(1)).unwrap();
    store.store(&kept_oauth, &stored(2)).unwrap();
    store.store(&removed, &stored(3)).unwrap();

    store.delete(&removed).unwrap();

    assert_eq!(store.load(&kept_vault).unwrap().unwrap().as_bytes(), &[1]);
    assert_eq!(store.load(&kept_oauth).unwrap().unwrap().as_bytes(), &[2]);
    assert!(store.load(&removed).unwrap().is_none());
}

#[test]
fn deleting_a_slot_allows_restoring_a_new_value() {
    let store = MemoryCredStore::new();
    store.store(&vault_keys(1), &stored(1)).unwrap();
    store.delete(&vault_keys(1)).unwrap();
    store.store(&vault_keys(1), &stored(9)).unwrap();
    assert_eq!(store.load(&vault_keys(1)).unwrap().unwrap().as_bytes(), &[9]);
}

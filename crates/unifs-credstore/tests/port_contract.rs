#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::str::FromStr;
use std::sync::Arc;

use proptest::prelude::*;
use unifs_credstore::{CredStore, CredentialSlot, MemoryCredStore, SecretBytes};
use unifs_types::VaultId;

fn vault_id(seed: u8) -> VaultId {
    VaultId::from_str(&format!("{seed:x}0000000-0000-4000-8000-000000000000")).unwrap()
}

fn slot(seed: u8) -> CredentialSlot {
    CredentialSlot::vault_keys(vault_id(seed))
}

fn exercise_contract<S: CredStore>(store: &S) {
    let first = slot(1);
    store.probe().unwrap();
    assert!(store.load(&first).unwrap().is_none());

    store.store(&first, &SecretBytes::new(vec![1, 2, 3])).unwrap();
    assert_eq!(store.load(&first).unwrap().unwrap().as_bytes(), &[1, 2, 3]);

    store.store(&first, &SecretBytes::new(vec![4])).unwrap();
    assert_eq!(store.load(&first).unwrap().unwrap().as_bytes(), &[4]);

    store.delete(&first).unwrap();
    assert!(store.load(&first).unwrap().is_none());
    store.delete(&first).unwrap();
}

#[test]
fn memory_adapter_satisfies_the_port_contract() {
    exercise_contract(&MemoryCredStore::new());
}

#[test]
fn adapters_are_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<MemoryCredStore>();
    assert_send_sync::<Arc<dyn CredStore>>();
}

#[test]
fn concurrent_writers_keep_slots_isolated() {
    let store = Arc::new(MemoryCredStore::new());
    std::thread::scope(|scope| {
        for seed in 1u8..=8 {
            let store = Arc::clone(&store);
            scope.spawn(move || {
                store.store(&slot(seed), &SecretBytes::new(vec![seed])).unwrap();
            });
        }
    });
    for seed in 1u8..=8 {
        assert_eq!(store.load(&slot(seed)).unwrap().unwrap().as_bytes(), &[seed]);
    }
}

proptest! {
    #[test]
    fn the_last_stored_value_always_wins(
        values in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 1..8),
    ) {
        let store = MemoryCredStore::new();
        let target = slot(1);
        for value in &values {
            store.store(&target, &SecretBytes::new(value.clone())).unwrap();
        }
        let last = values.last().unwrap();
        let loaded = store.load(&target).unwrap().unwrap();
        prop_assert_eq!(loaded.as_bytes(), last.as_slice());
    }

    #[test]
    fn any_bounded_value_round_trips(value in prop::collection::vec(any::<u8>(), 0..4096)) {
        let store = MemoryCredStore::new();
        let target = slot(2);
        store.store(&target, &SecretBytes::new(value.clone())).unwrap();
        let loaded = store.load(&target).unwrap().unwrap();
        prop_assert_eq!(loaded.as_bytes(), value.as_slice());
    }
}

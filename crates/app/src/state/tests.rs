use super::*;
use credstore::{CredStoreOperation, MemoryCredStore};

fn slot() -> CredentialSlot {
    CredentialSlot::vault_keys(
        VaultId::parse_str("33333333-3333-4333-8333-333333333333").expect("vault"),
    )
}

#[test]
fn the_update_sink_persists_rotated_credentials() {
    let store = Arc::new(MemoryCredStore::new());
    let sink = credential_update_sink(Arc::clone(&store) as Arc<dyn CredStore>, slot());
    sink.update(b"rotated credentials").expect("persist");
    let loaded = store.load(&slot()).expect("load").expect("stored");
    assert_eq!(loaded.as_bytes(), b"rotated credentials");
}

#[test]
fn a_store_failure_is_surfaced() {
    let store = Arc::new(MemoryCredStore::new().with_fault(CredStoreOperation::Store));
    let sink = credential_update_sink(store as Arc<dyn CredStore>, slot());
    let error = sink.update(b"rotated credentials").expect_err("store failure");
    assert_eq!(error.code(), "provider.transient");
}

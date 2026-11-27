#![cfg(all(
    feature = "os-keyring",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use unifs_credstore::{CredStore, KeyringCredStore};

#[test]
fn the_os_adapter_is_constructible_without_touching_the_store() {
    let store = KeyringCredStore::new();
    let shared: Arc<dyn CredStore> = Arc::new(store);
    assert!(Arc::strong_count(&shared) >= 1);
}

#[test]
fn the_os_adapter_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<KeyringCredStore>();
    assert_send_sync::<Arc<dyn CredStore>>();
}

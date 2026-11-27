#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::str::FromStr;

use unifs_credstore::{
    CredStore, CredentialSlot, Error, MemoryCredStore, SecretBytes, MAX_SECRET_BYTES,
};
use unifs_types::VaultId;

const PAYLOAD: [u8; 8] = [0x2a, 0x7f, 0x00, 0xff, 0x11, 0x22, 0x33, 0x44];

fn slot(seed: u8) -> CredentialSlot {
    CredentialSlot::vault_keys(
        VaultId::from_str(&format!("{seed:x}0000000-0000-4000-8000-000000000000")).unwrap(),
    )
}

fn manifest() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"))
        .expect("crate manifest is readable")
}

#[test]
fn the_in_memory_store_debug_never_shows_entries() {
    let store = MemoryCredStore::new();
    store.store(&slot(1), &SecretBytes::new(PAYLOAD.to_vec())).unwrap();
    let rendered = format!("{store:?}");
    assert!(!rendered.contains("42"), "{rendered}");
    assert!(!rendered.contains("127"), "{rendered}");
    assert!(!rendered.contains("255"), "{rendered}");
    assert!(!rendered.contains("2a"), "{rendered}");
    assert!(!rendered.contains("keys"), "{rendered}");
}

#[test]
fn obsessive_payloads_never_appear_in_error_rendering() {
    let store = MemoryCredStore::new();
    let oversized = SecretBytes::new(vec![0x5a; MAX_SECRET_BYTES + 1]);
    let error = store.store(&slot(1), &oversized).unwrap_err();
    let rendered = format!("{error} {error:?}");
    assert!(!rendered.contains("5a"), "{rendered}");
    assert!(!rendered.contains("90"), "{rendered}");
}

#[test]
fn every_error_renders_only_catalog_material() {
    for error in [
        Error::unavailable(),
        Error::entry_corrupt(),
        Error::operation_failed(),
        Error::internal_lock(),
    ] {
        let rendered = format!("{error} {error:?}");
        assert!(!rendered.contains(&PAYLOAD[0].to_string()), "{rendered}");
        assert!(rendered.contains("credstore."), "{rendered}");
    }
}

#[test]
fn manifest_uses_only_approved_dependencies() {
    let manifest = manifest();
    for approved in ["thiserror", "unifs-support", "unifs-types", "zeroize", "keyring", "proptest"]
    {
        assert!(manifest.contains(approved), "missing approved dependency {approved}");
    }
    for forbidden in ["anyhow", "secrecy", "tracing", "log =", "serde_json"] {
        assert!(!manifest.contains(forbidden), "forbidden dependency {forbidden}");
    }
}

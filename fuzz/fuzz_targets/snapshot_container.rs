#![no_main]

use libfuzzer_sys::fuzz_target;
use unifs_crypto::SecretKey;
use unifs_types::{VaultId, VaultRevision};
use unifs_vault::{DecodeLimits, SnapshotObjectName};

fuzz_target!(|data: &[u8]| {
    let Ok(vault_id) = VaultId::parse_str("11111111-1111-4111-8111-111111111111") else {
        return;
    };
    let name = SnapshotObjectName::new(VaultRevision(1));
    let key = SecretKey::from_bytes([7u8; 32]);
    let limits = DecodeLimits::new(1024 * 1024);
    let _ = unifs_vault::decode_snapshot(&name, &key, vault_id, data, &limits);
});

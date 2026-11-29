#![no_main]

use libfuzzer_sys::fuzz_target;
use crypto::SecretKey;
use types::{VaultId, VaultRevision};
use vault::{DecodeLimits, SnapshotObjectName};

fuzz_target!(|data: &[u8]| {
    let Ok(vault_id) = VaultId::parse_str("11111111-1111-4111-8111-111111111111") else {
        return;
    };
    let name = SnapshotObjectName::new(VaultRevision(1));
    let key = SecretKey::from_bytes([7u8; 32]);
    let limits = DecodeLimits::new(1024 * 1024);
    let _ = vault::decode_snapshot(&name, &key, vault_id, data, &limits);
});

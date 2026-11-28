#![no_main]

use libfuzzer_sys::fuzz_target;
use unifs_crypto::SecretKey;
use unifs_types::{KeyVersion, VaultId, VaultRevision};
use unifs_vault::{ChangeRecordName, DecodeLimits};

struct FixedRng;

impl unifs_support::Rng for FixedRng {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), unifs_support::Error> {
        dest.fill(0u8);
        Ok(())
    }
}

fuzz_target!(|data: &[u8]| {
    let Ok(vault_id) = VaultId::parse_str("11111111-1111-4111-8111-111111111111") else {
        return;
    };
    let Ok(name) = ChangeRecordName::new(VaultRevision(1), &mut FixedRng) else {
        return;
    };
    let key = SecretKey::from_bytes([7u8; 32]);
    let limits = DecodeLimits::new(1024 * 1024);
    let _ = unifs_vault::decode_change_record(&name, &key, KeyVersion(1), vault_id, data, &limits);
});

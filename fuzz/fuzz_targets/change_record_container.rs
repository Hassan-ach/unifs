#![no_main]

use libfuzzer_sys::fuzz_target;
use crypto::SecretKey;
use types::{KeyVersion, VaultId, VaultRevision};
use vault::{ChangeRecordName, DecodeLimits};

struct FixedRng;

impl support::Rng for FixedRng {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), support::Error> {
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
    let _ = vault::decode_change_record(&name, &key, KeyVersion(1), vault_id, data, &limits);
});

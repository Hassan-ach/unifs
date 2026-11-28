#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = unifs_crypto::ContainerHeader::decode(data);
});

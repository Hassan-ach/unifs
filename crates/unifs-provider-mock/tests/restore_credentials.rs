#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §5.2, §6.3: restore validates length, version, and registry ownership.

mod common;

use unifs_provider_api::ProviderFactory;

fn credential(counter: u64) -> Vec<u8> {
    let mut bytes = vec![1u8];
    bytes.extend_from_slice(&counter.to_be_bytes());
    bytes
}

#[test]
fn restore_rejects_invalid_credential_lengths() {
    let factory = common::default_factory(common::clock(0));
    assert_eq!(
        factory.restore(&[]).err().map(|error| error.code()),
        Some("provider.credentials.empty")
    );
    let too_long = vec![1u8; 4097];
    assert_eq!(
        factory.restore(&too_long).err().map(|error| error.code()),
        Some("provider.credentials.too_long")
    );
}

#[test]
fn restore_rejects_unknown_and_wrong_version_credentials() {
    let factory = common::default_factory(common::clock(0));
    assert_eq!(
        factory.restore(&credential(99)).err().map(|error| error.code()),
        Some("provider.credentials.rejected")
    );
    let mut wrong_version = credential(1);
    wrong_version[0] = 2;
    assert_eq!(
        factory.restore(&wrong_version).err().map(|error| error.code()),
        Some("provider.credentials.rejected")
    );
}

#[test]
fn restore_is_local_to_one_factory() {
    let first = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(first.authorize(&host)).expect("account");
    let bytes = account.credentials.bytes().to_vec();

    assert!(first.restore(&bytes).is_ok());
    let second = common::default_factory(common::clock(0));
    assert_eq!(
        second.restore(&bytes).err().map(|error| error.code()),
        Some("provider.credentials.rejected")
    );
}

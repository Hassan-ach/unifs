#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §5.2, §6.2: deterministic accounts, credentials, and cancel.

mod common;

use unifs_provider_api::{ProviderFactory, CREDENTIALS_MAX_LEN};

#[test]
fn cancelled_authorize_returns_no_account() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    host.cancel().set();

    let result = common::block_on(factory.authorize(&host));
    assert_eq!(result.err().map(|error| error.code()), Some("provider.cancelled"));
    assert_eq!(host.open_count(), 0);
}

#[test]
fn authorize_allocates_sequential_accounts_and_redacts_credentials() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));

    let first = common::block_on(factory.authorize(&host)).expect("first account");
    let second = common::block_on(factory.authorize(&host)).expect("second account");

    assert_eq!(first.display_identifier.as_str(), "user-1@mock.local");
    assert_eq!(second.display_identifier.as_str(), "user-2@mock.local");
    assert_eq!(format!("{:?}", first.credentials), "[redacted]");

    let bytes = first.credentials.bytes();
    assert_eq!(bytes.len(), 9);
    assert_eq!(bytes[0], 1);
    assert_eq!(&bytes[1..], &1u64.to_be_bytes());
    let bytes = second.credentials.bytes();
    assert_eq!(&bytes[1..], &2u64.to_be_bytes());
    assert!(bytes.len() <= CREDENTIALS_MAX_LEN);
    assert_eq!(host.open_count(), 0);

    let fixture = std::include_str!("fixtures/credential_layout.txt");
    let encoded = fixture
        .lines()
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .expect("fixture row");
    let mut laid_out = Vec::new();
    for byte in encoded.split_whitespace() {
        laid_out.push(u8::from_str_radix(byte, 16).expect("hex byte"));
    }
    assert_eq!(first.credentials.bytes(), laid_out.as_slice(), "spec §12 credential layout");
}

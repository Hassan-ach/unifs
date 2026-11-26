#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §5.3, §6.2: a failed host clock read creates no account.

mod common;

use unifs_provider_api::ProviderFactory;

#[test]
fn failing_host_clock_authorize_returns_internal_without_allocating() {
    let factory = common::default_factory(common::clock(0));
    let failing_host = common::TestHost::new(common::failing_clock());
    assert_eq!(
        common::block_on(factory.authorize(&failing_host)).err().map(|error| error.code()),
        Some("provider.internal")
    );
    assert_eq!(failing_host.open_count(), 0);

    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("next account");
    assert_eq!(account.display_identifier.as_str(), "user-1@mock.local");
}

//! spec §4.2: the mock identifies as `gdrive`, as the only v1 provider id.

mod common;

use unifs_provider_api::{ProviderFactory, ProviderId};

#[test]
fn identify_returns_gdrive() {
    let factory = common::default_factory(common::TestClock::new(0).shared());
    assert_eq!(factory.identify(), ProviderId::Gdrive);
}

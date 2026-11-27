mod common;

use unifs_provider_api::{ProviderFactory, ProviderId};

#[test]
fn identify_returns_gdrive() {
    let factory = common::default_factory(common::TestClock::new(0).shared());
    assert_eq!(factory.identify(), ProviderId::Gdrive);
}

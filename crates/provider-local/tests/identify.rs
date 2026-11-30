#![allow(clippy::expect_used)]

mod common;

use std::sync::Arc;

use provider_api::{Clock, ProviderFactory, ProviderId, QuotaState};
use provider_local::{
    build_dev_factory, build_dev_factory_with_reporter, build_factory, PersistReporter,
};

struct QuietReporter;

impl PersistReporter for QuietReporter {
    fn report(&self, _message: &str) {}
}

#[test]
fn identify_returns_gdrive() {
    let factory = common::default_factory(common::TestClock::new(0).shared());
    assert_eq!(factory.identify(), ProviderId::Gdrive);
}

#[test]
fn a_dev_factory_identifies_as_local() {
    let root = common::temp_root("dev-identity");
    let sleeper = Arc::new(common::StepSleeper::new());
    let factory = build_dev_factory(
        Arc::new(common::TestClock::new(0)) as Arc<dyn Clock>,
        common::DEFAULT_ALIGNMENT,
        true,
        QuotaState::Finite { total_bytes: common::DEFAULT_TOTAL, used_bytes: 0 },
        root.clone(),
        0,
        sleeper,
        common::dev_rng(),
    )
    .expect("dev factory");

    assert_eq!(factory.identify(), ProviderId::Local);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_production_dev_constructor_identifies_as_local() {
    let root = common::temp_root("dev-reporter-identity");
    let sleeper = Arc::new(common::StepSleeper::new());
    let factory = build_dev_factory_with_reporter(
        Arc::new(common::TestClock::new(0)) as Arc<dyn Clock>,
        common::DEFAULT_ALIGNMENT,
        true,
        QuotaState::Finite { total_bytes: common::DEFAULT_TOTAL, used_bytes: 0 },
        root.clone(),
        0,
        sleeper,
        common::dev_rng(),
        Arc::new(QuietReporter),
    )
    .expect("production dev factory");

    assert_eq!(factory.identify(), ProviderId::Local);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_test_factory_still_identifies_as_gdrive() {
    let factory = build_factory(
        Arc::new(common::TestClock::new(0)) as Arc<dyn Clock>,
        common::DEFAULT_ALIGNMENT,
        true,
        QuotaState::Finite { total_bytes: common::DEFAULT_TOTAL, used_bytes: 0 },
    )
    .expect("test factory");

    assert_eq!(factory.identify(), ProviderId::Gdrive);
}

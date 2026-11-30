#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::future::Future;
use std::sync::Arc;
use std::task::{Context, Waker};

use provider_api::{Clock, ProviderFactory, QuotaState};
use provider_local::{build_dev_factory, MockFactory, AUTHORIZE_CANCEL_POLL_MS};

fn dev_factory(
    clock: Arc<dyn Clock>,
    root: std::path::PathBuf,
    delay_ms: u64,
    sleeper: Arc<common::StepSleeper>,
) -> MockFactory {
    build_dev_factory(
        clock,
        common::DEFAULT_ALIGNMENT,
        true,
        QuotaState::Finite { total_bytes: common::DEFAULT_TOTAL, used_bytes: 0 },
        root,
        delay_ms,
        sleeper,
        common::dev_rng(),
    )
    .expect("valid dev factory configuration")
}

#[test]
fn a_delayed_authorize_stays_in_flight_until_the_delay_elapses() {
    let clock = common::TestClock::new(0);
    let sleeper = Arc::new(common::StepSleeper::new());
    let root = common::temp_root("delay-inflight");
    let factory = dev_factory(clock.shared(), root.clone(), 120_000, Arc::clone(&sleeper));

    let host = common::TestHost::new(clock.shared());
    let mut future = Box::pin(factory.authorize(&host));
    let mut context = Context::from_waker(Waker::noop());
    assert!(future.as_mut().poll(&mut context).is_pending());
    assert_eq!(factory.account_count(), 0);

    let account = common::drive_delayed(future, sleeper.as_ref(), &clock).expect("account");
    assert_eq!(account.display_identifier.as_str(), "user-1@mock.local");
    assert_eq!(factory.account_count(), 1);

    let requested = sleeper.requested();
    assert!(
        requested.iter().all(|millis| *millis <= AUTHORIZE_CANCEL_POLL_MS),
        "every sleep chunk respects the cancel poll window: {requested:?}"
    );
    assert_eq!(
        requested.iter().sum::<u64>(),
        120_000,
        "the chunks add up to exactly the configured delay: {requested:?}"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_delayed_authorize_reports_cancellation_while_in_flight() {
    let clock = common::TestClock::new(0);
    let sleeper = Arc::new(common::StepSleeper::new());
    let root = common::temp_root("delay-cancel");
    let factory = dev_factory(clock.shared(), root.clone(), 120_000, Arc::clone(&sleeper));

    let host = common::TestHost::new(clock.shared());
    let mut future = Box::pin(factory.authorize(&host));
    let mut context = Context::from_waker(Waker::noop());
    assert!(future.as_mut().poll(&mut context).is_pending());

    host.cancel().set();
    let error = match common::drive_delayed(future, sleeper.as_ref(), &clock) {
        Ok(_) => panic!("a cancelled authorize must not produce an account"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "provider.cancelled");
    assert_eq!(factory.account_count(), 0);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_zero_delay_dev_factory_authorizes_without_sleeping() {
    let clock = common::TestClock::new(0);
    let sleeper = Arc::new(common::StepSleeper::new());
    let root = common::temp_root("delay-zero");
    let factory = dev_factory(clock.shared(), root.clone(), 0, Arc::clone(&sleeper));

    let host = common::TestHost::new(clock.shared());
    let account = common::block_on(factory.authorize(&host)).expect("account");
    assert_eq!(account.display_identifier.as_str(), "user-1@mock.local");
    assert!(sleeper.requested().is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn an_unused_cancel_flag_does_not_stop_a_delayed_authorize() {
    let clock = common::TestClock::new(0);
    let sleeper = Arc::new(common::StepSleeper::new());
    let root = common::temp_root("delay-no-cancel");
    let factory = dev_factory(clock.shared(), root.clone(), 2_500, Arc::clone(&sleeper));

    let host = common::TestHost::new(clock.shared());
    let account =
        common::drive_delayed(factory.authorize(&host), sleeper.as_ref(), &clock).expect("account");
    assert_eq!(account.display_identifier.as_str(), "user-1@mock.local");
    assert!(!host.cancel().is_cancelled());
    assert_eq!(factory.account_count(), 1);
    let _ = std::fs::remove_dir_all(root);
}

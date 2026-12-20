#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{block_on, RecordingRetry, TestRng};
use storage::{decide_retry, plan_retry, Error, RetryAction, RetryPolicy};
use support::AppConfig;

fn policy() -> RetryPolicy {
    RetryPolicy::from(&AppConfig::defaults())
}

fn provider(error: provider_api::Error) -> Error {
    Error::Provider(error)
}

#[test]
fn transient_and_rate_limited_retry_below_the_maximum_and_fail_at_it() {
    let policy = policy();
    let mut rng = TestRng::new(1);
    let transient = provider(provider_api::Error::transient());
    let rate = provider(provider_api::Error::rate_limited(None));
    for attempt in 0..policy.max_retries() {
        assert!(matches!(
            decide_retry(&transient, attempt, &policy, &mut rng).expect("decision"),
            RetryAction::Retry { .. }
        ));
        assert!(matches!(
            decide_retry(&rate, attempt, &policy, &mut rng).expect("decision"),
            RetryAction::Retry { .. }
        ));
    }
    assert_eq!(
        decide_retry(&transient, policy.max_retries(), &policy, &mut rng).expect("decision"),
        RetryAction::Fail
    );
    assert_eq!(
        decide_retry(&rate, policy.max_retries(), &policy, &mut rng).expect("decision"),
        RetryAction::Fail
    );
}

#[test]
fn rate_limited_uses_the_advertised_retry_after() {
    let policy = policy();
    let mut rng = TestRng::new(6);
    let rate = provider(provider_api::Error::rate_limited(Some(9)));
    assert_eq!(
        decide_retry(&rate, 0, &policy, &mut rng).expect("decision"),
        RetryAction::Wait { delay_ms: 9 }
    );
    let control = RecordingRetry::new();
    assert!(block_on(plan_retry(&rate, 0, &policy, &mut rng, &control)).expect("plan"));
    assert_eq!(control.delays(), vec![9]);
}

#[test]
fn quota_waits_only_with_an_advertised_retry_after() {
    let policy = policy();
    let mut rng = TestRng::new(2);
    let with_after = provider(provider_api::Error::quota_exceeded(Some(42)));
    assert_eq!(
        decide_retry(&with_after, 0, &policy, &mut rng).expect("decision"),
        RetryAction::Wait { delay_ms: 42 }
    );
    let without = provider(provider_api::Error::quota_exceeded(None));
    assert_eq!(decide_retry(&without, 0, &policy, &mut rng).expect("decision"), RetryAction::Fail);
    assert_eq!(
        decide_retry(&with_after, policy.max_retries(), &policy, &mut rng).expect("decision"),
        RetryAction::Fail
    );
}

#[test]
fn auth_and_user_actions_surface_and_other_kinds_fail() {
    let policy = policy();
    let mut rng = TestRng::new(3);
    assert_eq!(
        decide_retry(&provider(provider_api::Error::auth_expired()), 0, &policy, &mut rng)
            .expect("decision"),
        RetryAction::UserActionRequired
    );
    assert_eq!(
        decide_retry(&provider(provider_api::Error::cancelled()), 0, &policy, &mut rng)
            .expect("decision"),
        RetryAction::UserActionRequired
    );
    assert_eq!(
        decide_retry(&provider(provider_api::Error::stat_not_found()), 0, &policy, &mut rng)
            .expect("decision"),
        RetryAction::Fail
    );
    assert_eq!(
        decide_retry(&Error::InvalidLayout, 0, &policy, &mut rng).expect("decision"),
        RetryAction::Fail
    );
    assert_eq!(
        decide_retry(
            &Error::InvalidTransition { state: "planned", event: "finish" },
            0,
            &policy,
            &mut rng
        )
        .expect("decision"),
        RetryAction::Fail
    );
}

#[test]
fn retry_control_receives_the_chosen_delay_and_failures_do_not_call_it() {
    let policy = policy();
    let mut rng = TestRng::new(4);
    let control = RecordingRetry::new();
    let transient = provider(provider_api::Error::transient());
    assert!(block_on(plan_retry(&transient, 0, &policy, &mut rng, &control)).expect("plan"));
    assert_eq!(control.delays().len(), 1);
    assert!(control.delays()[0] <= policy.backoff_base());

    let before = control.delays().len();
    assert!(
        !block_on(plan_retry(&Error::InvalidLayout, 0, &policy, &mut rng, &control)).expect("plan")
    );
    assert_eq!(control.delays().len(), before);
}

#[test]
fn exhausted_retries_do_not_call_the_control() {
    let policy = policy();
    let mut rng = TestRng::new(5);
    let control = RecordingRetry::new();
    let transient = provider(provider_api::Error::transient());
    assert!(!block_on(plan_retry(&transient, policy.max_retries(), &policy, &mut rng, &control))
        .expect("plan"));
    assert!(control.delays().is_empty());
}

struct CancellingRetry;

impl storage::RetryControl for CancellingRetry {
    fn before_retry(&self, _delay_ms: u64) -> storage::RetryFuture<'_> {
        Box::pin(async { Err(Error::Cancelled) })
    }
}

#[test]
fn a_cancelling_retry_control_surfaces_cancelled_instead_of_the_provider_error() {
    let policy = policy();
    let mut rng = TestRng::new(7);
    let control = CancellingRetry;
    let transient = provider(provider_api::Error::transient());
    let result = block_on(plan_retry(&transient, 0, &policy, &mut rng, &control));
    let error = result.expect_err("cancelled");
    assert!(error.is_cancelled());
    assert_eq!(error, Error::Cancelled);
}

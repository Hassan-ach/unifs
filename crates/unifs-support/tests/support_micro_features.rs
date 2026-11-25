//! Integration tests for specs/unifs-support.md §11 micro-features.

#![cfg(feature = "test-util")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod fixtures;

fn fixture_get(cfg: &AppConfig, key: &str) -> u64 {
    match key {
        "argon2.memory_kib" => u64::from(cfg.argon2_memory_kib()),
        "argon2.iterations" => u64::from(cfg.argon2_iterations()),
        "argon2.parallelism" => u64::from(cfg.argon2_parallelism()),
        "container.segment_size" => u64::from(cfg.container_segment_size()),
        "transport.piece_size" => u64::from(cfg.transport_piece_size()),
        "transport.concurrency_per_account" => u64::from(cfg.transport_concurrency_per_account()),
        "transport.max_retries" => u64::from(cfg.transport_max_retries()),
        "transport.backoff_base" => cfg.transport_backoff_base(),
        "transport.backoff_cap" => cfg.transport_backoff_cap(),
        "placement.headroom" => cfg.placement_headroom(),
        "sync.poll_interval" => cfg.sync_poll_interval(),
        "orphan.safety_window" => cfg.orphan_safety_window(),
        "compaction.max_records" => u64::from(cfg.compaction_max_records()),
        "compaction.max_age" => cfg.compaction_max_age(),
        "compaction.keep_snapshots" => u64::from(cfg.compaction_keep_snapshots()),
        "compression.zstd_level" => i64::from(cfg.compression_zstd_level()) as u64,
        "thumbnail.max_edge" => u64::from(cfg.thumbnail_max_edge()),
        "bus.progress_max_rate" => u64::from(cfg.bus_progress_max_rate()),
        other => panic!("unknown fixture key {other}"),
    }
}

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use proptest::prelude::*;
use tracing_subscriber::layer::SubscriberExt as _;
use unifs_support::test_util::{FailingRng, FixedSeedRng, SteppedClock};
use unifs_support::{
    argon2_bounds, backoff_bound, build_config, jittered_delay, retry_decision,
    retry_decision_with_jitter, validate_timestamp, AppConfig, Clock, ConfigValue, Error,
    ErrorKindOf, RetryAction, RetryPolicy, Rng,
};
use unifs_types::{
    BindingId, CloudObjectName, Error as TypesError, ErrorKind, LookupId, ProviderObjectId, VaultId,
};

// MF1 clock_contract (§4.1, §6.4)

struct FixedClock {
    unix_ms: i64,
}

impl Clock for FixedClock {
    fn now(&self) -> Result<unifs_types::Timestamp, Error> {
        validate_timestamp(self.unix_ms)
    }
}

struct InvalidClock;

impl Clock for InvalidClock {
    fn now(&self) -> Result<unifs_types::Timestamp, Error> {
        validate_timestamp(-1)
    }
}

#[test]
fn clock_now_within_bounds() {
    let clock = FixedClock { unix_ms: 1_700_000_000_000 };
    let ts = clock.now().unwrap();
    assert_eq!(ts.unix_ms, 1_700_000_000_000);
}

#[test]
fn stepped_clock_advances_one_ms() {
    let mut clock = SteppedClock::new(1_000);
    let a = clock.step_now().unwrap();
    let b = clock.step_now().unwrap();
    assert_eq!(b.unix_ms - a.unix_ms, 1);
}

#[test]
fn invalid_clock_maps_to_bug() {
    let err = InvalidClock.now().unwrap_err();
    assert_eq!(err.code(), "support.clock.invalid_timestamp");
    assert_eq!(err.stable_kind(), ErrorKind::Bug);
}

#[test]
fn equal_timestamps_allowed() {
    let clock = FixedClock { unix_ms: 42 };
    assert_eq!(clock.now().unwrap(), clock.now().unwrap());
}

// MF2 rng_fill_bytes

#[test]
fn rng_zero_length_no_op() {
    let mut rng = FixedSeedRng::new(1);
    let mut buf = [];
    rng.fill_bytes(&mut buf).unwrap();
}

#[test]
fn fixed_seed_reproducible() {
    let seed = fixtures::fixed_seed_seed();
    let mut a = FixedSeedRng::new(seed);
    let mut b = FixedSeedRng::new(seed);
    let mut buf_a = [0u8; 16];
    let mut buf_b = [0u8; 16];
    a.fill_bytes(&mut buf_a).unwrap();
    b.fill_bytes(&mut buf_b).unwrap();
    assert_eq!(buf_a, buf_b);
    assert_eq!(buf_a, fixtures::fixed_seed_bytes16());
}

#[test]
fn different_seeds_differ() {
    let mut a = FixedSeedRng::new(1);
    let mut b = FixedSeedRng::new(2);
    let mut buf_a = [0u8; 32];
    let mut b_buf = [0u8; 32];
    a.fill_bytes(&mut buf_a).unwrap();
    b.fill_bytes(&mut b_buf).unwrap();
    assert_ne!(buf_a, b_buf);
}

#[test]
fn failing_rng_entropy_unavailable() {
    let mut rng = FailingRng;
    let err = rng.fill_bytes(&mut [0u8; 1]).unwrap_err();
    assert_eq!(err.code(), "support.rng.entropy_unavailable");
    assert_eq!(err.stable_kind(), ErrorKind::Bug);
}

#[test]
fn failing_rng_empty_buffer_ok() {
    let mut rng = FailingRng;
    rng.fill_bytes(&mut []).unwrap();
}

proptest! {
    #[test]
    fn rng_fill_any_length(seed: u64, len in 0usize..256) {
        let mut rng = FixedSeedRng::new(seed);
        let mut buf = vec![0u8; len];
        rng.fill_bytes(&mut buf).unwrap();
    }
}

// MF3 rng_next_u64

#[test]
fn next_u64_matches_big_endian_bytes() {
    let seed = fixtures::fixed_seed_seed();
    let mut rng = FixedSeedRng::new(seed);
    let mut buf = [0u8; 8];
    rng.fill_bytes(&mut buf).unwrap();
    let from_u64 = {
        let mut r2 = FixedSeedRng::new(seed);
        r2.next_u64().unwrap()
    };
    assert_eq!(from_u64, u64::from_be_bytes(buf));
}

#[test]
fn next_u64_fixture_values() {
    let seed = fixtures::fixed_seed_seed();
    let mut rng = FixedSeedRng::new(seed);
    assert_eq!(rng.next_u64().unwrap(), fixtures::fixed_seed_u64_1());
    assert_eq!(rng.next_u64().unwrap(), fixtures::fixed_seed_u64_2());
}

#[test]
fn next_u64_propagates_entropy_failure() {
    let mut rng = FailingRng;
    assert!(rng.next_u64().is_err());
}

// MF4 error_kind_trait

fn all_constructible_types_errors() -> Vec<TypesError> {
    vec![
        VaultId::parse_str("not-a-uuid").unwrap_err(),
        LookupId::parse_hex(&"a".repeat(31)).unwrap_err(),
        LookupId::parse_hex(&"g".repeat(32)).unwrap_err(),
        BindingId::parse_hex(&"a".repeat(31)).unwrap_err(),
        CloudObjectName::parse_hex(&"a".repeat(31)).unwrap_err(),
        ProviderObjectId::parse_bytes(&[0xFF, 0xFE]).unwrap_err(),
    ]
}

#[test]
fn error_kind_trait_maps_integrity_or_bug_only() {
    for err in all_constructible_types_errors() {
        let kind = err.error_kind_of();
        assert!(matches!(kind, ErrorKind::Integrity | ErrorKind::Bug), "unexpected kind {kind:?}");
    }
}

// MF5 support_error_values

#[test]
fn support_error_codes_and_context() {
    let err = Error::out_of_range("argon2.memory_kib", 1, 2);
    assert_eq!(err.code(), "support.config.out_of_range");
    assert_eq!(err.detail(), unifs_support::ErrorDetail::OutOfRange);
    let ctx = err.context().unwrap();
    assert_eq!(ctx.key_path(), "argon2.memory_kib");
    let debug = format!("{err:?}");
    assert!(!debug.contains("config.toml"));
}

#[test]
fn error_accessors_expose_only_stable_data() {
    let err = Error::out_of_range("argon2.memory_kib", 111_111, 222_222);
    assert_eq!(err.code(), "support.config.out_of_range");
    assert_eq!(err.detail(), unifs_support::ErrorDetail::OutOfRange);
    let ctx = err.context().unwrap();
    assert_eq!(ctx.key_path(), "argon2.memory_kib");
    assert_eq!((ctx.bound_lo(), ctx.bound_hi()), (Some(111_111), Some(222_222)));
    assert_eq!(err.stable_kind(), ErrorKind::UserActionRequired);
    let plain = Error::parse();
    assert!(plain.context().is_none());
}

// MF6 config_defaults

#[test]
fn config_defaults_match_fixture() {
    let cfg = AppConfig::defaults();
    let parsed: std::collections::HashMap<_, _> =
        fixtures::parse_default_values().into_iter().collect();
    for (key, want) in &parsed {
        let got = fixture_get(&cfg, key);
        assert_eq!(got, *want, "key {key}");
    }
    assert_eq!(parsed.len(), 18);
    let built = build_config(std::iter::empty::<(&str, ConfigValue)>()).unwrap();
    assert_eq!(built, cfg);
}

// MF7 config_merge_unknown_keys

#[test]
fn unknown_keys_ignored() {
    let cfg = build_config([
        ("unknown.key", ConfigValue::U32(1)),
        ("transport.max_retries", ConfigValue::U32(7)),
    ])
    .unwrap();
    assert_eq!(cfg.transport_max_retries(), 7);
    assert_eq!(cfg.argon2_memory_kib(), AppConfig::defaults().argon2_memory_kib());
}

#[test]
fn merge_order_independent() {
    let a = build_config([
        ("transport.max_retries", ConfigValue::U32(2)),
        ("sync.poll_interval", ConfigValue::U64(120_000)),
    ])
    .unwrap();
    let b = build_config([
        ("sync.poll_interval", ConfigValue::U64(120_000)),
        ("transport.max_retries", ConfigValue::U32(2)),
    ])
    .unwrap();
    assert_eq!(a, b);
}

// MF8 config_range_validation — spot + property per field table

#[test]
fn build_config_accepts_owned_string_keys() {
    let key = String::from("transport.max_retries");
    let cfg = build_config([(key, ConfigValue::U32(9))]).unwrap();
    assert_eq!(cfg.transport_max_retries(), 9);
}

#[test]
fn argon2_memory_below_range() {
    let err = build_config([("argon2.memory_kib", ConfigValue::U32(1))]).unwrap_err();
    assert_eq!(err.code(), "support.config.out_of_range");
    assert_eq!(err.context().unwrap().key_path(), "argon2.memory_kib");
}

#[test]
fn wrong_type_rejected() {
    let err = build_config([("transport.backoff_base", ConfigValue::U32(1))]).unwrap_err();
    assert_eq!(err.code(), "support.config.invalid_type");
}

// MF9 config_relation_validation

#[test]
fn backoff_base_greater_than_cap_rejected() {
    let err = build_config([
        ("transport.backoff_base", ConfigValue::U64(100_000)),
        ("transport.backoff_cap", ConfigValue::U64(1)),
    ])
    .unwrap_err();
    assert_eq!(err.code(), "support.config.relation_violation");
}

#[test]
fn equal_backoff_values_ok() {
    build_config([
        ("transport.backoff_base", ConfigValue::U64(1000)),
        ("transport.backoff_cap", ConfigValue::U64(1000)),
    ])
    .unwrap();
}

#[test]
fn zero_retries_ok() {
    build_config([("transport.max_retries", ConfigValue::U32(0))]).unwrap();
}

#[test]
fn keep_snapshots_zero_rejected() {
    let err = build_config([("compaction.keep_snapshots", ConfigValue::U32(0))]).unwrap_err();
    assert_eq!(err.code(), "support.config.out_of_range");
}

// MF10 config_accessors_and_bounds

#[test]
fn accessors_return_merged_values() {
    let cfg = build_config([("bus.progress_max_rate", ConfigValue::U32(42))]).unwrap();
    assert_eq!(cfg.bus_progress_max_rate(), 42);
    let (m, i, p) = argon2_bounds(&cfg);
    assert_eq!((m.min(), m.max()), (19_456, 524_288));
    assert_eq!((i.min(), i.max()), (2, 10));
    assert_eq!((p.min(), p.max()), (1, 16));
}

#[test]
fn app_config_shareable_across_threads() {
    let cfg = Arc::new(AppConfig::defaults());
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let cfg = Arc::clone(&cfg);
            std::thread::spawn(move || cfg.transport_max_retries())
        })
        .collect();
    for h in handles {
        assert_eq!(h.join().unwrap(), 5);
    }
}

#[test]
fn retry_policy_accessors_match_config() {
    let cfg = AppConfig::defaults();
    let policy = RetryPolicy::from(&cfg);
    assert_eq!(policy.max_retries(), cfg.transport_max_retries());
    assert_eq!(policy.backoff_base(), cfg.transport_backoff_base());
    assert_eq!(policy.backoff_cap(), cfg.transport_backoff_cap());
}

// MF11 retry_transient_and_rate_limited

#[test]
fn transient_retries_until_max() {
    let policy = RetryPolicy::from(&AppConfig::defaults());
    for attempt in 0..policy.max_retries() {
        let action = retry_decision(ErrorKind::Transient, attempt, None, &policy);
        assert!(matches!(action, unifs_support::RetryAction::Retry { .. }));
    }
    let fail = retry_decision(ErrorKind::Transient, policy.max_retries(), None, &policy);
    assert!(matches!(fail, unifs_support::RetryAction::Fail));
}

// MF12 retry_special_kinds — table driven via fixture

#[test]
fn retry_table_fixture() {
    for row in fixtures::parse_retry_table() {
        let policy = RetryPolicy::from(&AppConfig::defaults());
        let action = retry_decision(row.kind, row.attempt, row.retry_after, &policy);
        assert_eq!(action, row.expected, "{row:?}");
    }
}

// MF13 backoff_bound

#[test]
fn backoff_attempt_zero_is_base() {
    let policy = RetryPolicy::from(&AppConfig::defaults());
    assert_eq!(backoff_bound(0, &policy), 500);
}

#[test]
fn backoff_never_exceeds_cap() {
    let policy = RetryPolicy::from(&AppConfig::defaults());
    for attempt in 0..40 {
        assert!(backoff_bound(attempt, &policy) <= policy.backoff_cap());
    }
}

proptest! {
    #[test]
    fn backoff_saturating_large_attempt(attempt in 0u32..80) {
        let policy = RetryPolicy::from(&AppConfig::defaults());
        let bound = backoff_bound(attempt, &policy);
        prop_assert!(bound <= policy.backoff_cap());
    }
}

// MF14 jittered_delay

struct FixedDrawRng(u64);

impl Rng for FixedDrawRng {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Error> {
        for (slot, byte) in dest.iter_mut().zip(self.0.to_be_bytes()) {
            *slot = byte;
        }
        Ok(())
    }
}

#[test]
fn jitter_within_bound_fixed_seed() {
    let policy = RetryPolicy::from(&AppConfig::defaults());
    let mut rng = FixedSeedRng::new(fixtures::fixed_seed_seed());
    for attempt in 0..5 {
        let bound = backoff_bound(attempt, &policy);
        let delay = jittered_delay(attempt, &policy, &mut rng).unwrap();
        assert!(delay <= bound);
    }
}

#[test]
fn jitter_exact_fixed_seed_values() {
    let policy = RetryPolicy::from(&AppConfig::defaults());
    let mut rng = FixedSeedRng::new(fixtures::fixed_seed_seed());
    let expected = fixtures::expected_jitters();
    assert_eq!(expected.len(), 5);
    for (attempt, want) in expected.into_iter().enumerate() {
        let attempt = u32::try_from(attempt).unwrap();
        assert_eq!(jittered_delay(attempt, &policy, &mut rng).unwrap(), want, "attempt {attempt}");
    }
}

#[test]
fn jitter_zero_and_bound_reachable() {
    let policy = RetryPolicy::from(&AppConfig::defaults());
    let bound = backoff_bound(0, &policy);
    let mut zero = FixedDrawRng(0);
    assert_eq!(jittered_delay(0, &policy, &mut zero).unwrap(), 0);
    let mut at_bound = FixedDrawRng(bound);
    assert_eq!(jittered_delay(0, &policy, &mut at_bound).unwrap(), bound);
}

#[test]
fn jitter_propagates_rng_failure() {
    let policy = RetryPolicy::from(&AppConfig::defaults());
    let mut rng = FailingRng;
    assert!(jittered_delay(0, &policy, &mut rng).is_err());
}

#[test]
fn combined_decision_jitters_retry_only() {
    let policy = RetryPolicy::from(&AppConfig::defaults());
    let mut rng = FixedDrawRng(7);
    assert_eq!(
        retry_decision_with_jitter(ErrorKind::Transient, 0, None, &policy, &mut rng).unwrap(),
        RetryAction::Retry { delay_ms: 7 }
    );
    assert_eq!(
        retry_decision_with_jitter(ErrorKind::QuotaExceeded, 0, Some(1234), &policy, &mut rng)
            .unwrap(),
        RetryAction::Wait { delay_ms: 1234 }
    );
    assert_eq!(
        retry_decision_with_jitter(ErrorKind::Integrity, 0, None, &policy, &mut rng).unwrap(),
        RetryAction::Fail
    );
    assert_eq!(
        retry_decision_with_jitter(ErrorKind::AuthExpired, 0, None, &policy, &mut rng).unwrap(),
        RetryAction::UserActionRequired
    );
    let mut failing = FailingRng;
    assert!(
        retry_decision_with_jitter(ErrorKind::Integrity, 0, None, &policy, &mut failing).is_ok()
    );
    assert!(
        retry_decision_with_jitter(ErrorKind::Transient, 0, None, &policy, &mut failing).is_err()
    );
}

// MF15 feature_and_log_gate

static CAPTURE: Mutex<Option<Vec<String>>> = Mutex::new(None);

struct CaptureVisitor(String);

impl tracing::field::Visit for CaptureVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        let _ = writeln!(self.0, "{}={value:?}", field.name());
    }
}

struct CaptureLayer;

impl<S> tracing_subscriber::Layer<S> for CaptureLayer
where
    S: tracing::Subscriber,
{
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let mut visitor = CaptureVisitor(String::new());
        event.record(&mut visitor);
        if let Ok(mut guard) = CAPTURE.lock() {
            if let Some(buf) = guard.as_mut() {
                buf.push(visitor.0);
            }
        }
    }
}

#[test]
fn logs_contain_no_secrets_on_error_paths() {
    let subscriber = tracing_subscriber::Registry::default().with(CaptureLayer);
    tracing::subscriber::with_default(subscriber, || {
        *CAPTURE.lock().unwrap() = Some(Vec::new());
        let errors = [
            Error::out_of_range("argon2.memory_kib", 111_111, 222_222),
            Error::invalid_type("transport.backoff_base"),
            Error::relation_violation(),
            Error::parse(),
            Error::invalid_timestamp(),
            Error::entropy_unavailable(),
        ];
        for err in &errors {
            tracing::error!(code = err.code(), detail = ?err.detail(), context = ?err.context());
        }
        let mut rng = FailingRng;
        if let Err(err) = rng.next_u64() {
            tracing::error!(code = err.code());
        }
    });
    let lines = CAPTURE.lock().unwrap().clone().unwrap_or_default();
    assert!(!lines.is_empty(), "capture layer observed no events");
    assert!(lines.iter().any(|line| line.contains("support.config.out_of_range")));
    assert!(lines.iter().any(|line| line.contains("support.rng.entropy_unavailable")));
    for line in &lines {
        assert!(!line.contains("password"), "secret-like token in log: {line}");
        assert!(!line.contains("secret"), "secret-like token in log: {line}");
        assert!(!line.contains("2864434397110627411"), "seed in log: {line}");
        assert!(!line.contains("65536"), "config value in log: {line}");
    }
}

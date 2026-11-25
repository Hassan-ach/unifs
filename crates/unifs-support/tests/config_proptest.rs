//! Property tests for config validation (specs/unifs-support.md §11 MF8).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use proptest::prelude::*;

use unifs_support::{build_config, AppConfig, ConfigValue};

proptest! {
    #[test]
    fn merge_preserves_valid_overrides(
        max_retries in 0u32..=255u32,
        poll in 1u64..=86_400_000u64,
    ) {
        let cfg = build_config([
            ("transport.max_retries", ConfigValue::U32(max_retries)),
            ("sync.poll_interval", ConfigValue::U64(poll)),
        ])
        .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(cfg.transport_max_retries(), max_retries);
        prop_assert_eq!(cfg.sync_poll_interval(), poll);
    }

    #[test]
    fn unknown_keys_never_fail(valid in 1u32..=1000u32) {
        build_config([
            ("not.a.real.key", ConfigValue::U32(valid)),
            ("also.fake", ConfigValue::U64(u64::from(valid))),
        ])
        .map_err(|e| TestCaseError::fail(format!("{e}")))?;
    }
}

#[test]
fn built_config_matches_defaults_round_trip() {
    let cfg = build_config(std::iter::empty::<(&'static str, ConfigValue)>()).unwrap();
    assert_eq!(cfg, AppConfig::defaults());
}

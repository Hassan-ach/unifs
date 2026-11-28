#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use unifs_support::{build_config, ConfigValue};

#[derive(Debug)]
struct RangeCase {
    key: &'static str,
    valid: ConfigValue,
    below: ConfigValue,
    above: ConfigValue,
}

fn cases() -> Vec<RangeCase> {
    vec![
        RangeCase {
            key: "argon2.memory_kib",
            valid: ConfigValue::U32(65_536),
            below: ConfigValue::U32(19_455),
            above: ConfigValue::U32(524_289),
        },
        RangeCase {
            key: "argon2.iterations",
            valid: ConfigValue::U32(3),
            below: ConfigValue::U32(1),
            above: ConfigValue::U32(11),
        },
        RangeCase {
            key: "argon2.parallelism",
            valid: ConfigValue::U32(4),
            below: ConfigValue::U32(0),
            above: ConfigValue::U32(17),
        },
        RangeCase {
            key: "container.segment_size",
            valid: ConfigValue::U32(1_048_576),
            below: ConfigValue::U32(0),
            above: ConfigValue::U32(16_777_217),
        },
        RangeCase {
            key: "transport.concurrency_per_account",
            valid: ConfigValue::U32(3),
            below: ConfigValue::U32(0),
            above: ConfigValue::U32(65),
        },
        RangeCase {
            key: "transport.max_retries",
            valid: ConfigValue::U32(5),
            below: ConfigValue::U32(0),
            above: ConfigValue::U32(256),
        },
        RangeCase {
            key: "transport.backoff_base",
            valid: ConfigValue::U64(500),
            below: ConfigValue::U64(0),
            above: ConfigValue::U64(86_400_001),
        },
        RangeCase {
            key: "transport.backoff_cap",
            valid: ConfigValue::U64(60_000),
            below: ConfigValue::U64(0),
            above: ConfigValue::U64(86_400_001),
        },
        RangeCase {
            key: "sync.poll_interval",
            valid: ConfigValue::U64(60_000),
            below: ConfigValue::U64(0),
            above: ConfigValue::U64(86_400_001),
        },
        RangeCase {
            key: "compaction.max_records",
            valid: ConfigValue::U32(100),
            below: ConfigValue::U32(0),
            above: ConfigValue::U32(1_000_001),
        },
        RangeCase {
            key: "compaction.max_age",
            valid: ConfigValue::U64(604_800_000),
            below: ConfigValue::U64(0),
            above: ConfigValue::U64(u64::MAX),
        },
        RangeCase {
            key: "compaction.keep_snapshots",
            valid: ConfigValue::U32(3),
            below: ConfigValue::U32(0),
            above: ConfigValue::U32(101),
        },
        RangeCase {
            key: "compression.zstd_level",
            valid: ConfigValue::I32(3),
            below: ConfigValue::I32(0),
            above: ConfigValue::I32(23),
        },
        RangeCase {
            key: "vault.decode_limit_bytes",
            valid: ConfigValue::U64(134_217_728),
            below: ConfigValue::U64(1_048_575),
            above: ConfigValue::U64(17_179_869_185),
        },
        RangeCase {
            key: "vault.object_limit_bytes",
            valid: ConfigValue::U64(268_435_456),
            below: ConfigValue::U64(1_048_575),
            above: ConfigValue::U64(17_179_869_185),
        },
        RangeCase {
            key: "thumbnail.max_edge",
            valid: ConfigValue::U32(160),
            below: ConfigValue::U32(0),
            above: ConfigValue::U32(4097),
        },
        RangeCase {
            key: "bus.progress_max_rate",
            valid: ConfigValue::U32(10),
            below: ConfigValue::U32(0),
            above: ConfigValue::U32(1001),
        },
    ]
}

#[test]
fn each_field_accepts_valid_value() {
    for case in cases() {
        build_config([(case.key, case.valid)]).unwrap_or_else(|e| panic!("{case:?}: {e}"));
    }
}

#[test]
fn each_field_rejects_below_range() {
    for case in &cases() {
        if case.key == "transport.max_retries" {
            continue;
        }
        let err = build_config([(case.key, case.below)])
            .expect_err(&format!("{:?} below should fail", case.key));
        assert_eq!(err.code(), "support.config.out_of_range");
        assert_eq!(err.context().map(|c| c.key_path()), Some(case.key));
    }
}

#[test]
fn each_field_rejects_above_range() {
    for case in &cases() {
        if case.key == "compaction.max_age" {
            continue;
        }
        let err = build_config([(case.key, case.above)])
            .expect_err(&format!("{:?} above should fail", case.key));
        assert_eq!(err.code(), "support.config.out_of_range");
    }
}

#[test]
fn piece_size_rejects_zero() {
    let err = build_config([("transport.piece_size", ConfigValue::U32(0))]).unwrap_err();
    assert_eq!(err.code(), "support.config.out_of_range");
}

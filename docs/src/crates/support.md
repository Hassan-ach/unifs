# support

## Purpose

`support` holds the small cross-cutting pieces the engine crates share: the `Clock` and `Rng` ports, the `ErrorKindOf` bridge, retry and backoff decisions, and the validated `AppConfig`. It does not implement system time, entropy, file loading, sleeping or persistence. The system clock and entropy source are supplied by `app`; `testkit` supplies a manual clock.

```mermaid
flowchart TD
    S["support"] --> P["ports: Clock, Rng"]
    S --> B["bridge: ErrorKindOf"]
    S --> R["retry: decision, backoff, jitter"]
    S --> C["config: AppConfig, build_config"]
    P --> P1["no production impl: app and testkit supply them"]
    R --> R1["pure decision; RNG only for jitter"]
    C --> C1["validated once, private fields"]
```

## Position in the workspace

- Depends on [`types`](types.md) for `Timestamp`, `ValidateShape`, `ErrorKind` and `Error`. No other workspace dependency.
- Direct dependents: [`app`](app.md), [`credstore`](credstore.md), [`crypto`](crypto.md), [`db`](db.md), [`oauth-kit`](oauth-kit.md), [`provider-api`](provider-api.md), [`provider-gdrive`](provider-gdrive.md), [`provider-local`](provider-local.md), [`storage`](storage.md), [`sync`](sync.md), [`testkit`](testkit.md) and [`vault`](vault.md). [`daemon`](daemon.md) reaches it through `app`.
- Not used by [`ipc`](ipc.md), [`protocol`](protocol.md), [`vfs`](vfs.md), [`media`](media.md), [`ui-cli`](ui-cli.md) or [`ui-nsh`](ui-nsh.md). `protocol`, `vfs` and `media` depend on `types` alone, `ipc` adds `protocol`, and `ui-nsh` depends on `ipc`, `protocol` and `types`.
- It exists so that injected time, injected randomness, retry policy and tunables have one definition instead of one per engine crate. It is part of the `ENGINE` list in `scripts/check-dependency-rules.sh` and must not depend on a provider implementation.

```mermaid
flowchart LR
    S["support"]
    S --> A["app"] --> D["daemon: indirect"]
    S --> E["engine crates, providers and testkit"]
    N["ipc, protocol, vfs, media, ui-cli, ui-nsh"] -.->|"no dependency"| S
```

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    DEPS["workspace dependencies: types"] --> support
    support --> USERS["workspace dependents: app, credstore, crypto, db, oauth-kit, provider-api, provider-gdrive, provider-local, storage, sync, testkit, vault"]

```

## Main types and traits

| Name | Rustdoc link | Role |
| --- | --- | --- |
| `Clock` | [trait.Clock.html](../api/support/trait.Clock.html) | Injected wall clock; returns a validated `Timestamp`. |
| `Rng` | [trait.Rng.html](../api/support/trait.Rng.html) | Injected random byte source; `next_u64` is derived from `fill_bytes`. |
| `validate_timestamp` | [fn.validate_timestamp.html](../api/support/fn.validate_timestamp.html) | Converts unix milliseconds into a `Timestamp` using the `types` range check. |
| `ErrorKindOf` | [trait.ErrorKindOf.html](../api/support/trait.ErrorKindOf.html) | Lets a crate's own error type report a `types::ErrorKind`. |
| `Error` | [struct.Error.html](../api/support/struct.Error.html) | Error value with a stable code, detail and optional context. |
| `ErrorDetail` | [enum.ErrorDetail.html](../api/support/enum.ErrorDetail.html) | Sub-reason for `support::Error`. |
| `ErrorContext` | [struct.ErrorContext.html](../api/support/struct.ErrorContext.html) | Optional key path and numeric bounds attached to a config error. |
| `RetryPolicy` | [struct.RetryPolicy.html](../api/support/struct.RetryPolicy.html) | Retry count, backoff base and backoff cap, read from `AppConfig`. |
| `RetryAction` | [enum.RetryAction.html](../api/support/enum.RetryAction.html) | Decision: retry, wait, fail or ask the user. |
| `retry_decision` | [fn.retry_decision.html](../api/support/fn.retry_decision.html) | Pure mapping from error kind and attempt to a `RetryAction`. |
| `retry_decision_with_jitter` | [fn.retry_decision_with_jitter.html](../api/support/fn.retry_decision_with_jitter.html) | Runs `retry_decision` and fills the delay of `Retry` actions from the RNG. |
| `backoff_bound` | [fn.backoff_bound.html](../api/support/fn.backoff_bound.html) | Exponential backoff bound for an attempt, capped by policy. |
| `jittered_delay` | [fn.jittered_delay.html](../api/support/fn.jittered_delay.html) | Uniform delay in `0..=backoff_bound` using the supplied RNG. |
| `AppConfig` | [struct.AppConfig.html](../api/support/struct.AppConfig.html) | Validated application configuration with private fields and getters. |
| `build_config` | [fn.build_config.html](../api/support/fn.build_config.html) | Builds an `AppConfig` from supplied key/value pairs over the defaults. |
| `ConfigValue` | [enum.ConfigValue.html](../api/support/enum.ConfigValue.html) | Typed input value: `U32`, `U64` or `I32`. |
| `BoundedU32` | [struct.BoundedU32.html](../api/support/struct.BoundedU32.html) | Read-only `min`/`max` pair for a bounded `u32`. |
| `argon2_bounds` | [fn.argon2_bounds.html](../api/support/fn.argon2_bounds.html) | Returns the fixed Argon2 memory, iteration and parallelism bounds. |

`FixedSeedRng`, `SteppedClock` and `FailingRng` are test helpers behind the `test-util` feature. Rustdoc does not contain a page for them; see `crates/support/src/test_util.rs`.

```mermaid
classDiagram
    class Clock {
        <<trait>>
        +now()
    }
    class Rng {
        <<trait>>
        +fill_bytes()
        +next_u64()
    }
    class ErrorKindOf {
        <<trait>>
        +kind() ErrorKind
    }
    class RetryPolicy {
        +max_retries
        +backoff_base
        +backoff_cap
    }
    class RetryAction {
        Retry
        Wait
        Fail
        UserActionRequired
    }
    class AppConfig {
        +defaults()
        +getters
    }
    class Error {
        +code()
        +detail()
        +context()
        +stable_kind()
    }
    RetryPolicy --> RetryAction : retry_decision
    AppConfig --> RetryPolicy : From
    Clock ..> Error : invalid_timestamp
    Rng ..> Error : entropy_unavailable
```

## How it works

### Building configuration

1. `build_config` starts from `AppConfig::defaults`.
2. It collects the supplied pairs into a `HashMap`.
3. It walks the `FIELDS` table in `crates/support/src/config/fields.rs` in order.
4. For each field it looks up the key. A missing key uses the default from the table. A wrong `ConfigValue` variant returns `support.config.invalid_type`. A value outside the field's range returns `support.config.out_of_range`.
5. The field's setter writes the value into the private `AppConfig` field.
6. After all fields, `transport.backoff_base` must be less than or equal to `transport.backoff_cap`; otherwise the call returns `support.config.relation_violation`.
7. The finished `AppConfig` is returned.

Keys that are not in `FIELDS` are never read and never cause an error.

### Deserializing configuration

`AppConfig` derives `Deserialize` with `#[serde(try_from = "AppConfigWire")]`. The wire form is a set of nested tables (`[argon2]`, `[transport]`, `[vault]`, …). Its fields are optional. `TryFrom` pushes every present value into `build_config`, so deserialization applies the same ranges and relation check as direct construction. `AppConfigWire` is private to the crate.

### Clock and RNG

`Clock::now` returns `Result<Timestamp, Error>`. An implementation reads its source and either calls `validate_timestamp` or builds a `Timestamp` directly. `support` provides no production implementation. `validate_timestamp` maps any out-of-range value to `support.clock.invalid_timestamp`.

`Rng::fill_bytes` fills the destination. `Rng::next_u64` fills an 8-byte buffer and reads it big-endian. A zero-length destination must succeed, including on `FailingRng`. A source failure becomes `support.rng.entropy_unavailable`.

### Retry decisions

1. `RetryPolicy::from(&AppConfig)` copies `transport.max_retries`, `transport.backoff_base` and `transport.backoff_cap`.
2. `retry_decision(kind, attempt, retry_after_ms, policy)` checks `attempt < max_retries`.
3. `Transient` and `RateLimited` return `Retry { delay_ms: 0 }` below the limit, otherwise `Fail`.
4. `AuthExpired` and `UserActionRequired` always return `UserActionRequired`.
5. `QuotaExceeded` returns `Wait { delay_ms }` only when a retry-after value is present and the attempt is below the limit; otherwise `Fail`.
6. `NotFound`, `Integrity`, `Conflict` and `Bug` always return `Fail`.
7. `jittered_delay` computes `backoff_bound(attempt)` and returns `draw % (bound + 1)`.
8. `retry_decision_with_jitter` replaces the delay of `Retry` actions with a jittered delay. It leaves `Wait` values unchanged.

`backoff_bound` is `min(backoff_base * 2^attempt, backoff_cap)`, with saturating multiplication and a checked shift. Attempt `0` equals `backoff_base`.

The diagram shows how `retry_decision` maps an error kind and attempt to a `RetryAction`, and where `retry_decision_with_jitter` adds the delay.

```mermaid
flowchart TD
    R["retry_decision(kind, attempt, retry_after_ms, policy)"] --> K{"kind"}
    K -->|"Transient / RateLimited"| L{"attempt below max_retries"}
    L -->|yes| RT["Retry { delay_ms: 0 }"]
    L -->|no| F["Fail"]
    K -->|QuotaExceeded| Q{"retry_after_ms present and attempt below max_retries"}
    Q -->|yes| W["Wait { delay_ms: retry_after_ms }"]
    Q -->|no| F
    K -->|"AuthExpired / UserActionRequired"| U["UserActionRequired"]
    K -->|"NotFound / Integrity / Conflict / Bug"| F
    RT -.->|"retry_decision_with_jitter"| J["jittered_delay: draw % (bound + 1)"]
    J --> RJ["Retry { delay_ms }"]
```

## Key design decisions

- **Time and randomness are traits.** Engine crates never call the system clock or an entropy API directly. Tests inject deterministic implementations, and production wiring stays in `app`. See [ports and injection](../concepts/ports-and-injection.md).
- **The decision is separate from the jitter.** `retry_decision` is pure and infallible; randomness enters only through `jittered_delay`. A caller can test the policy without an RNG, and an entropy failure is reported where it happens.
- **Configuration is a table.** Each key's name, type, default, bounds and setter sit in one `FieldSpec`. Adding a key means one table row plus one getter, not a new parser branch.
- **Fields are private.** Outside the crate an `AppConfig` can only come from `defaults`, `build_config` or `Deserialize`. Each path applies the same bounds, so a value that escapes the crate is valid.
- **Errors carry codes, not sentences.** `code` is stable and machine-facing; `context` carries the key path and numeric bounds when they help. Rendering belongs to the caller.
- **Error kinds are a shared classification, not a shared error enum.** `ErrorKindOf` lets `crypto`, `db`, `oauth-kit`, `provider-api`, `storage`, `sync` and `vault` keep their own error types and still expose one `types::ErrorKind` for retry decisions.
- **Retry waits are explicit.** The policy returns `Wait` for a provider-supplied retry-after, which is distinct from a computed backoff. The caller decides whether it can sleep.
- **Test utilities are feature-gated.** Deterministic RNG and stepped clock code is absent from release builds unless `test-util` is enabled.

```mermaid
flowchart LR
    F["FieldSpec row: name, type, default, bounds, setter"] --> B["build_config"]
    F --> G["one getter on AppConfig"]
    B --> A["AppConfig: private fields"]
    A --> D["Deserialize via AppConfigWire"]
    D --> B
    A --> V["a valid value escapes the crate"]
```

## Errors

`support::Error` has a private `code: &'static str`, a private `detail: ErrorDetail`, and an optional private `ErrorContext`. Accessors are `code()`, `detail()`, `context()` and `stable_kind()`.

| Code | Detail | `stable_kind()` | Cause |
| --- | --- | --- | --- |
| `support.config.invalid_type` | `InvalidType` | `UserActionRequired` | A key received the wrong `ConfigValue` variant. |
| `support.config.out_of_range` | `OutOfRange` | `UserActionRequired` | A value is outside the field's range. Context carries the key path and bounds. |
| `support.config.relation_violation` | `RelationViolation` | `UserActionRequired` | `transport.backoff_base` is greater than `transport.backoff_cap`. |
| `support.config.parse` | `Parse` | `UserActionRequired` | Reserved for configuration text that could not be parsed. `support` does not parse files. |
| `support.clock.invalid_timestamp` | `InvalidTimestamp` | `Bug` | The clock produced a timestamp outside the `types` range. |
| `support.rng.entropy_unavailable` | `EntropyUnavailable` | `Bug` | The random source failed. |

Only `invalid_type` and `out_of_range` carry `ErrorContext`. The context exposes `key_path()`, `bound_lo()` and `bound_hi()`. The shared handling model is described in [error model](../concepts/error-model.md).

Callers:

- `crates/app/src/config_file.rs` probes each key with `build_config`, records a failure as a `ConfigWarning` with the error code, and leaves the default in place. A final failure falls back to `AppConfig::defaults`. `config_file` also reuses the same code strings for TOML type errors and parse failures.
- Retry callers propagate the error from `jittered_delay` when the RNG fails. The decision itself does not fail.
- Clock callers propagate `support.clock.invalid_timestamp`; `app` wraps it in `AppError::Support`.

`support::Error` does not implement `ErrorKindOf`. Use `stable_kind()`. The trait is implemented for `types::Error`.

```mermaid
flowchart TD
    E["support::Error"] --> CFG["support.config.*"]
    E --> CLK["support.clock.invalid_timestamp"]
    E --> RNG["support.rng.entropy_unavailable"]
    CFG --> K1["UserActionRequired"]
    CLK --> K2["Bug"]
    RNG --> K2
    CFG --> CX["ErrorContext: key path, bounds"]
    K1 --> H["caller asks the user to fix config"]
    K2 --> H2["caller propagates the failure"]
```

## Configuration and features

Cargo features:

| Feature | Default | Effect |
| --- | --- | --- |
| `test-util` | off | Exposes `support::test_util` with `SteppedClock`, `FixedSeedRng` and `FailingRng`. |

Configuration keys accepted by `build_config` (see [configuration](../concepts/configuration.md)):

| Key | Type | Default | Allowed range |
| --- | --- | --- | --- |
| `argon2.memory_kib` | `u32` | `65536` | `19456..=524288` |
| `argon2.iterations` | `u32` | `3` | `2..=10` |
| `argon2.parallelism` | `u32` | `4` | `1..=16` |
| `container.segment_size` | `u32` | `1048576` | `1..=16777216` |
| `transport.piece_size` | `u32` | `8388608` | `1..=4294967295` |
| `transport.concurrency_per_account` | `u32` | `3` | `1..=64` |
| `transport.max_retries` | `u32` | `5` | `0..=255` |
| `transport.backoff_base` | `u64` | `500` | `1..=86400000` |
| `transport.backoff_cap` | `u64` | `60000` | `1..=86400000` |
| `placement.headroom` | `u64` | `104857600` | `0..=u64::MAX` |
| `sync.poll_interval` | `u64` | `60000` | `1..=86400000` |
| `orphan.safety_window` | `u64` | `86400000` | `0..=u64::MAX` |
| `vault.decode_limit_bytes` | `u64` | `134217728` | `1048576..=17179869184` |
| `vault.object_limit_bytes` | `u64` | `268435456` | `1048576..=17179869184` |
| `compaction.max_records` | `u32` | `100` | `1..=1000000` |
| `compaction.max_age` | `u64` | `604800000` | `1..=u64::MAX` |
| `compaction.keep_snapshots` | `u32` | `3` | `1..=100` |
| `compression.zstd_level` | `i32` | `3` | `1..=22` |
| `thumbnail.max_edge` | `u32` | `160` | `1..=4096` |
| `bus.progress_max_rate` | `u32` | `10` | `1..=1000` |

Cross-key rule: `transport.backoff_base <= transport.backoff_cap`.

`argon2_bounds` ignores its `&AppConfig` argument and returns the fixed bounds `(19456..=524288, 2..=10, 1..=16)`. These match the table above. There are no other tunable constants in this crate.

```mermaid
flowchart LR
    K["19 config keys in FIELDS"] --> V["validated AppConfig"]
    K --> R["cross-key rule: backoff_base &lt;= backoff_cap"]
    F["--features test-util"] --> TU["test_util: SteppedClock, FixedSeedRng, FailingRng"]
    F --> MT["support_micro_features target runs"]
    D["default build"] --> X["no test_util module"]
```

## Testing

- `crates/support/src/unit_tests.rs` covers defaults through `build_config`, backoff growth, `Integrity` never retrying, config error kinds, and deserialization with a hand-written serde deserializer.
- `crates/support/tests/config_ranges.rs` checks a table of keys with a valid value, a value below the range and a value above the range, plus a zero `transport.piece_size` case. The below-range loop skips `transport.max_retries`, which allows zero; the above-range loop skips `compaction.max_age`, which has no above-range value.
- `crates/support/tests/config_proptest.rs` checks that valid overrides survive, unknown keys never fail, and an empty build equals `AppConfig::defaults`.
- `crates/support/tests/feature_gate.rs` builds temporary probe crates and runs `cargo check --offline`. It checks that a build with no features works, that `support::test_util` is absent without `test-util`, and that `AppConfig`, `RetryPolicy` and `Error` fields cannot be written from outside.
- `crates/support/tests/support_micro_features.rs` runs only with `test-util`. It covers clocks, RNGs, error mapping, retry behaviour, config merging, argon2 bounds, thread sharing and log redaction. Fixtures live in `crates/support/tests/fixtures/` and pin defaults, a retry decision table and fixed-seed RNG outputs.

Run the crate tests with:

```sh
cargo nextest run -p support --features test-util
```

Without `--features test-util`, the `support_micro_features` target is skipped because of `required-features` in `crates/support/Cargo.toml`.

```mermaid
flowchart LR
    U["src/unit_tests.rs"] --> U1["defaults, backoff growth, Integrity never retries, config kinds, deserialize"]
    R["tests/config_ranges.rs"] --> R1["valid / below / above per key + zero piece_size"]
    P["tests/config_proptest.rs"] --> P1["overrides survive, unknown keys ignored, empty build equals defaults"]
    G["tests/feature_gate.rs"] --> G1["probe crates: no feature, test_util absent, private fields"]
    M["tests/support_micro_features.rs with test-util"] --> M1["clocks, RNG, retry, merging, argon2, threads, redaction"]
```

## Gotchas

- `attempt` is zero-based and `max_retries` is the number of retries, not the number of total tries. With the default `5`, attempts `0` through `4` retry and attempt `5` fails.
- `max_retries = 0` disables retries for `Transient` and `RateLimited`, but `AuthExpired` still returns `UserActionRequired`, not `Fail`.
- `retry_decision` ignores the retry-after value for `RateLimited`. Only `QuotaExceeded` produces `Wait`.
- `Retry { delay_ms: 0 }` is a placeholder. A caller that uses `retry_decision` directly must compute the delay with `jittered_delay`; otherwise it retries immediately.
- `retry_decision_with_jitter` jitters only `Retry`. A `Wait` keeps the provider's exact delay.
- `jittered_delay` is uniform in `0..=bound`, and the bound is inclusive. The modulo operation has a small bias when `bound + 1` does not divide `2^64`.
- `AppConfig` is not a round-trip serialization format. `Deserialize` expects nested tables through `AppConfigWire`, while the derived `Serialize` writes the private fields as a flat struct with names such as `argon2_memory_kib`. Serializing and deserializing the same value silently yields defaults.
- Defaults exist twice: in `AppConfig::defaults` and in the `FIELDS` table. The fixture test in `support_micro_features` compares 20 keys and catches drift, but a new key must be added to both places.
- `build_config` ignores unknown keys silently. A typo in a key name produces no error and leaves the default in place.
- Duplicate supplied keys collapse in the intermediate `HashMap`; the last value wins. No error is reported.
- `argon2_bounds` ignores the config it is given. It reports the allowed bounds, not the current values.
- `Clock` requires `Send + Sync`; `Rng` does not. Random sources are passed as `&mut dyn Rng`, and generic code cannot move one across threads because the trait does not require `Send`.
- `SteppedClock::now` returns the current value without advancing. Only `step_now` advances, and it advances after returning the current millisecond.
- `support::Error` has `stable_kind()` but does not implement `ErrorKindOf`. Import the trait only for error types that implement it, such as `types::Error`.

```mermaid
flowchart LR
    A["attempt is zero-based"] --> A1["max_retries = 5 retries attempts 0 through 4"]
    B["Retry has delay_ms = 0"] --> B1["caller must jitter or retries immediately"]
    C["Serialize is flat, Deserialize expects nested tables"] --> C1["round trip silently yields defaults"]
    D["unknown keys are ignored"] --> D1["a typo leaves the default in place"]
    E["defaults exist twice"] --> E1["a new key must update defaults and FIELDS"]
```

# unifs-support

Crate specification for injected time and randomness, the error-kind mapping trait, the retry and backoff policy, and local configuration types. Companion to technical-spec.md sections 3.1, 3.2, 4.1, 4.3, 4.4, 4.5, 10.4, 12.4, 14 and 17. Implements no blueprint section by itself; it supplies the infrastructure that blueprint.md 15.1, 19 and 21 assume.

---

## 1. Purpose and boundaries

### 1.1 What this crate does

- Defines the `Clock` and `Rng` traits through which every engine crate obtains time and randomness, as required by technical-spec.md 4.1 and AGENTS.md spec rules.
- Defines the trait implemented for `types::Error` that returns the stable `ErrorKind`; the enum itself lives in `unifs-types` (specs/unifs-types.md 7.3).
- Defines the pure retry decision and backoff computation of technical-spec.md 10.4 and 4.5.
- Defines the `AppConfig` value type, the in-code defaults and the accepted ranges of technical-spec.md 4.5, and pure validation and merge of supplied values.

### 1.2 What this crate must never do

- Perform I/O directly: no filesystem, network, database, credential store, browser or OS clock/CSPRNG access in this crate (technical-spec.md 4.1; AGENTS.md spec rules). The OS CSPRNG adapter belongs to `unifs-app`; fake components belong to test code and `unifs-testkit` (technical-spec.md 3.1, 3.2).
- Sleep, poll, schedule, spawn tasks, or contain tokio or other runtime-specific types (technical-spec.md 4.6, 10.4).
- Create, hold, log or derive secrets: passwords, keys, recovery keys, OAuth tokens, authorization codes, opaque credentials or file contents (technical-spec.md 5.2, 7.7; blueprint.md 15.3).
- Make cryptographic decisions, define key schedules, envelope, container or vault formats, or store any value in the vault (technical-spec.md 7; blueprint.md 6.3).
- Own provider contracts, message-bus types, bus error context assembly, placement, sync, journal transitions or vault operations (technical-spec.md 3.2, 4.3, 6, 8.3; specs/unifs-types.md 1.2).
- Own the vault-replicated `StorageConfig`, which is a type of `unifs-types` (specs/unifs-types.md 5.4, 8).
- Panic, use `unwrap` or `expect` outside tests, or use `unsafe` (technical-spec.md 4.1; AGENTS.md).

---

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What crosses the boundary |
| --- | --- | --- |
| Depends on (workspace) | `unifs-types` | `ErrorKind`, error type and identifier/value types named in the config and error-mapping contracts (technical-spec.md 3.1; specs/unifs-types.md 2.1) |
| Depended on by | `unifs-provider-api`, `unifs-oauth-kit`, `unifs-credstore`, `unifs-crypto`, `unifs-vault`, `unifs-db`, `unifs-storage`, `unifs-sync` | `Clock`, `Rng`, `AppConfig`, retry policy, error-kind trait (technical-spec.md 3.1) |
| Depended on by | `unifs-app` | Composes the OS adapters and loads config.toml; never the reverse (technical-spec.md 3.2, 4.5) |
| Depended on by | `unifs-testkit` | Fake clock and RNG for the shared test suites (technical-spec.md 3.1) |
| Must not be depended on by | `unifs-ui-*` | UI isolation rule (technical-spec.md 3.2) |

### 2.2 Parent document sections

| Section | Role in this spec |
| --- | --- |
| technical-spec.md 3.1 | Crate responsibility and workspace row |
| technical-spec.md 3.2, 4.1 | Ports and adapters; injected time and randomness; pure decision logic |
| technical-spec.md 4.3, 4.4 | Stable error kinds; logging and redaction bans |
| technical-spec.md 4.5, 16 items 10 and 11 | Configuration defaults, accepted ranges and their owners |
| technical-spec.md 10.4 | Retry decision inputs and outcomes |
| technical-spec.md 12.4 | Bounds checked before derivation on recovery |
| technical-spec.md 14, 17 phase 1 | Test layers, coverage floor and build order |

Out of scope here: technical-spec.md 5 (bus shapes), 6 (provider contract), 7 (crypto formats), 8 (vault encoding), 9 (database), 11 (sync protocol), 12 (device flows other than bounds validation).

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| Clock | Injected source of UTC instants wrapped as a `types::Timestamp`; replaces direct OS time access in tests (technical-spec.md 4.1, 9.1) |
| Rng | Injected source of random bytes; OS CSPRNG in release, fixed-seed implementation only under the `test-util` feature (technical-spec.md 4.1, 7.1) |
| Error-kind trait | Contract in this crate implemented for `types::Error`, returning `types::ErrorKind`; the enum stays in `unifs-types` (specs/unifs-types.md 7.3) |
| Stable error kind | One of the nine kinds in technical-spec.md 4.3; the only input retry and prompt logic may use |
| Retry action | One of retry with backoff, wait for an advertised duration, fail locally, or require user action (technical-spec.md 10.4) |
| Attempt | Number of already-failed tries for one operation; zero for the first try, incremented by the caller |
| Backoff bound | Largest delay produced by the exponential rule before jitter; limited by the cap (technical-spec.md 4.5) |
| Full jitter | Selection of the actual delay from the whole inclusive range from zero to the backoff bound (technical-spec.md 4.5) |
| AppConfig | Immutable local configuration value tree loaded from config.toml with in-code fallbacks (technical-spec.md 4.5); not the vault `StorageConfig` |
| Accepted range | Bounds on a configuration value that must be checked before the value is used, in particular for Argon2id header values (technical-spec.md 4.5, 12.4) |
| Owner | Component responsible for a value: support for defaults and bounds, `unifs-app` for the config.toml file, `unifs-crypto` for values recorded in objects |

---

## 4. Public contract

All operations are pure or trait methods with no I/O of their own. Side effects are stated explicitly; otherwise there are none. Errors are `support::Error` mapped per section 7.

### 4.1 Clock

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| clock_now | none | `types::Timestamp` | An implementation is injected by the composing crate | Value lies within the timestamp bounds of specs/unifs-types.md 5.3; reflects the implementation's current UTC instant at millisecond precision | support.clock.invalid_timestamp | none |

Ordering by clock value is not guaranteed to be strictly increasing; tests use a stepped fake clock (technical-spec.md 4.1). Provider-assigned creation times, not this clock, decide same-revision conflicts (technical-spec.md 11.1).

### 4.2 Rng

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| fill_bytes | Destination byte count | That many bytes written to the destination | Exclusive access to the Rng instance; count is non-negative | In release the bytes come from the OS CSPRNG (technical-spec.md 7.1); under `test-util` they are the reproducible fixed sequence | support.rng.entropy_unavailable | Advances RNG state |
| next_u64 | none | 64-bit unsigned value | Exclusive access to the Rng instance | Value is the eight bytes from fill_bytes interpreted big-endian | support.rng.entropy_unavailable | Advances RNG state |

A zero-length request is a successful no-op that does not advance state. There is no reseed operation and no distribution sampling operation in v1.

### 4.3 Error-kind trait

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| error_kind_of | Reference to `types::Error` | `types::ErrorKind` | none | Equals the mapping in specs/unifs-types.md 7.3 for every current error variant; total and deterministic | none | none |

The trait is implemented here for the enum defined in `unifs-types`. It never inspects message text and never returns a kind outside the nine in technical-spec.md 4.3.

### 4.4 Retry and backoff

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| retry_decision | Stable error kind, attempt number, optional advertised retry-after duration; immutable policy snapshot | Retry action from section 6.2 | Snapshot built from a validated AppConfig | Matches the decision table in section 6.2 exactly for every kind and attempt | none | none |
| backoff_bound | Attempt number; immutable policy snapshot | Delay in milliseconds | Snapshot built from a validated AppConfig | Equals section 6.3 rule; result never exceeds the cap | none | none |
| jittered_delay | Attempt number; immutable policy snapshot; Rng instance | Delay in milliseconds | Exclusive access to Rng; snapshot validated | Result is inside the inclusive range from zero to backoff_bound | support.rng.entropy_unavailable | Advances RNG state |

A Retry action carries the delay from jittered_delay; a Wait action carries the advertised retry-after value unchanged. Support never performs the wait (technical-spec.md 10.4).

### 4.5 Configuration

| Operation | Input | Output | Preconditions | Postconditions | Errors | Side effects |
| --- | --- | --- | --- | --- | --- | --- |
| build_config | Map of supplied key paths to typed values | Immutable AppConfig | Values already decoded by the composing crate (Q1-A) | Merge, validation order and defaults follow section 6.1; all section 5.1 fields populated | support.config.* | none |
| config_access | Key path from section 5.1 on an AppConfig | Value of the type in section 5.1 | Key path exists in section 5.1 | Returns the merged value; no computation | none | none |
| argon2_bounds | AppConfig | Accepted memory, iteration and parallelism ranges | Config validated | Returns the ranges of section 5.1 rows 1 to 3 | none | none |

Unknown key paths are ignored, not stored and not rejected (section 6.1). AppConfig is immutable after construction.

---

## 5. Data and formats

### 5.1 AppConfig fields

Order is the validation and fixture order. All values are local; units are exact. Defaults come from technical-spec.md 4.5; ranges without a stated bound in that section are defaults set here (section 14).

| # | Key path | Type and unit | Default | Allowed range | Notes |
| --- | --- | --- | --- | --- | --- |
| 1 | argon2.memory_kib | 32-bit unsigned, KiB | 65536 (initial) | 19456 to 524288 inclusive | Accepted bound checked before derivation (technical-spec.md 12.4); stored in envelope header (7.3) |
| 2 | argon2.iterations | 32-bit unsigned, count | 3 (initial) | 2 to 10 inclusive | Same acceptance rule |
| 3 | argon2.parallelism | 32-bit unsigned, count | 4 (initial) | 1 to 16 inclusive | Same acceptance rule |
| 4 | container.segment_size | 32-bit unsigned, bytes | 1048576 | 1 to 16777216 inclusive | Bound from specs/unifs-types.md 5.4; the per-vault value lives in vault StorageConfig |
| 5 | transport.piece_size | 32-bit unsigned, bytes | 8388608 | 1 to 4294967295 inclusive | Provider piece alignment is checked at upload, not here (technical-spec.md 6.3) |
| 6 | transport.concurrency_per_account | 32-bit unsigned, count | 3 | 1 to 64 inclusive | Upper bound set here to bound resource use |
| 7 | transport.max_retries | 32-bit unsigned, count | 5 | 0 to 255 inclusive | Number of retries; attempt counts from zero |
| 8 | transport.backoff_base | 64-bit unsigned, ms | 500 | 1 to 86400000 inclusive | Must not exceed transport.backoff_cap |
| 9 | transport.backoff_cap | 64-bit unsigned, ms | 60000 | 1 to 86400000 inclusive | Must not be less than transport.backoff_base |
| 10 | placement.headroom | 64-bit unsigned, bytes | 104857600 | 0 to 18446744073709551615 inclusive | Per account (technical-spec.md 16 item 11) |
| 11 | sync.poll_interval | 64-bit unsigned, ms | 60000 | 1 to 86400000 inclusive | Poll and pre/post-commit checks use this value |
| 12 | orphan.safety_window | 64-bit unsigned, ms | 86400000 | 0 to 18446744073709551615 inclusive | Zero means every unreferenced object is old enough |
| 13 | compaction.max_records | 32-bit unsigned, count | 100 | 1 to 1000000 inclusive | Change-record trigger |
| 14 | compaction.max_age | 64-bit unsigned, ms | 604800000 | 1 to 18446744073709551615 inclusive | Age trigger |
| 15 | compaction.keep_snapshots | 32-bit unsigned, count | 3 | 1 to 100 inclusive | At least one snapshot retained |
| 16 | compression.zstd_level | 32-bit signed, level | 3 | 1 to 22 inclusive | Vault objects only, never file contents (technical-spec.md 7.5) |
| 17 | thumbnail.max_edge | 32-bit unsigned, pixels | 160 | 1 to 4096 inclusive | 8192-byte cap per thumbnail from specs/unifs-types.md 5.6 |
| 18 | bus.progress_max_rate | 32-bit unsigned, events per second | 10 | 1 to 1000 inclusive | Coalescing limit (technical-spec.md 5.2) |
| 19 | vault.decode_limit_bytes | 64-bit unsigned, bytes | 134217728 | 1048576 to 17179869184 inclusive | Maximum decoded vault-object size; also enforced before encoding |
| 20 | vault.object_limit_bytes | 64-bit unsigned, bytes | 268435456 | 1048576 to 17179869184 inclusive | Maximum downloaded vault-object size |

Key paths are the dotted names above. Grouping in config.toml is by prefix (for example a `transport` table holding `piece_size`); parsing the file is the job of `unifs-app` (Q1-A).

### 5.2 Error and decision values

No secret-bearing field exists in any support type. Error values carry a stable code string from section 7.2, a static detail token identifying the failing rule, and optional safe context limited to a key path from section 5.1 and numeric bound values. No file text, raw value, provider text or secret is included.

Retry actions are in-process values with these fields:

| Action | Carried value |
| --- | --- |
| Retry | Delay in milliseconds from jittered_delay |
| Wait | Advertised retry-after duration in milliseconds, unchanged |
| Fail | none |
| UserActionRequired | none |

### 5.3 Versioning and formats

This crate owns no binary format, no wire layout and no golden format file. config.toml has no schema version field in v1; unknown keys are ignored so future keys can be added without a format change (section 6.1). Format goldens for envelope, container and vault objects remain in `unifs-crypto` and `unifs-vault` (technical-spec.md 14).

---

## 6. Behavior

### 6.1 Configuration precedence and validation order

1. Supplied typed values are checked in the row order of section 5.1. Unknown paths are skipped.
2. A supplied value outside its allowed range produces support.config.out_of_range with that key path; a value of the wrong type produces support.config.invalid_type.
3. After all keys, the cross-field rule that backoff_base must not exceed backoff_cap is checked; a violation produces support.config.relation_violation.
4. Absent keys take the defaults in section 5.1. No value is clamped, rounded or inferred from another key.
5. One `build_config` call returns either one immutable value or the first error.
6. A composing loader that fills `AppConfig` from a file (unifs-app) rejects an invalid key individually and re-validates the remaining keys, so that key takes its default. A cross-field violation discards every key in that rule and re-validates with their defaults. The loader reports each rejection with the file path and the key path, or the relation code for a cross-field rule.

The phase 2 benchmark may confirm or adjust the three argon2 defaults; because they are read from configuration, no code change is needed (technical-spec.md 4.5, 16 item 10, 17 phase 2).

### 6.2 Retry decision table

The attempt number is the count of prior failures; the caller increments it. The maximum comes from transport.max_retries in the policy snapshot.

| Stable error kind | Condition | Action |
| --- | --- | --- |
| Transient | attempt less than max_retries | Retry with jittered backoff |
| Transient | attempt equal to or greater than max_retries | Fail |
| RateLimited | attempt less than max_retries | Retry with jittered backoff |
| RateLimited | attempt equal to or greater than max_retries | Fail |
| AuthExpired | any | UserActionRequired |
| UserActionRequired | any | UserActionRequired |
| QuotaExceeded | retry-after present and attempt less than max_retries | Wait for the advertised duration |
| QuotaExceeded | retry-after absent or attempt at or above max_retries | Fail |
| NotFound | any | Fail |
| Integrity | any | Fail |
| Conflict | any | Fail |
| Bug | any | Fail |

Integrity and Conflict are never retried blindly (technical-spec.md 10.4). No other kind can be returned by the current error enums; a future kind added to `unifs-types` must be added to this table before it can be mapped (specs/unifs-types.md 7.1).

### 6.3 Backoff computation

In this order: multiply the base by two raised to the attempt number; if that product would exceed the cap, use the cap instead; the result is the bound in milliseconds. Multiplication saturates, and the cap in section 5.1 keeps the bound within a representable range. The actual delay is the remainder of one 64-bit draw from the Rng modulo one more than the bound; zero is a valid delay and the bound itself is reachable. The draw is used for jitter only, never for keys, nonces or object names (technical-spec.md 7.1).

### 6.4 Immutability, concurrency and crash points

- AppConfig, policy snapshots and all decision values are immutable and safe to share across threads.
- Rng instances require exclusive access; Clock implementations are safe to share and may be stepped in tests.
- No type uses interior mutability. No operation holds a lock, awaits, or spawns work.
- This crate has no journaled state and no crash points.

---

## 7. Errors

### 7.1 Error type

One `thiserror` enum belongs to this crate (technical-spec.md 4.3). Each variant carries a stable code, a static detail token and optional safe context as in section 5.2. Error values never store config file content, secrets or provider text.

### 7.2 Kind mapping

| Situation | Code | Stable kind |
| --- | --- | --- |
| Supplied value of wrong type | support.config.invalid_type | UserActionRequired |
| Supplied value outside allowed range | support.config.out_of_range | UserActionRequired |
| backoff_base greater than backoff_cap | support.config.relation_violation | UserActionRequired |
| config.toml text cannot be decoded by the composing crate | support.config.parse | UserActionRequired |
| Injected clock returns a value outside timestamp bounds | support.clock.invalid_timestamp | Bug |
| Rng cannot obtain entropy | support.rng.entropy_unavailable | Bug |

Invalid local configuration requires the user to correct a file, so it uses UserActionRequired rather than the parse-time Integrity mapping used for untrusted cloud data in specs/unifs-types.md 7.3. Retry and backoff operations cannot fail on their own inputs; the only error they can propagate is the Rng entropy failure from section 4.4.

### 7.3 Bus boundary

This crate does not assemble the three-field bus error envelope. `unifs-protocol` maps code and kind and builds context without secrets (technical-spec.md 4.3; specs/unifs-types.md 7.4).

---

## 8. Configuration

| Concern | Owner | Detail |
| --- | --- | --- |
| config.toml path, file reading and TOML decoding | `unifs-app` | Q1-A; no TOML parser dependency is added to this crate |
| Defaults, accepted ranges, validation and merge | `unifs-support` | Section 5.1 and 6.1 |
| Argon2 header bound enforcement before derivation | `unifs-crypto` | Uses argon2_bounds from section 4.5 (technical-spec.md 12.4) |
| Per-vault segment size and encryption default | `unifs-types` StorageConfig; `unifs-vault` encodes it | Not read directly from local config by this crate (specs/unifs-types.md 5.4, 8) |
| Piece alignment | `unifs-provider-api` capabilities; `unifs-storage` checks it | Not a config.toml value (technical-spec.md 6.1, 10.2) |
| Fixed-seed RNG availability | Build configuration | Only under `test-util`; release builds never enable it (technical-spec.md 4.1) |
| OS CSPRNG and clock adapters | `unifs-app` | Injected into engine crates; no adapter code here (technical-spec.md 3.2, 4.1) |

No parameter in section 5.1 is hard-coded in decision logic: consumers receive it through AppConfig (AGENTS.md spec rules).

---

## 9. Security and privacy

| Rule | Detail |
| --- | --- |
| No secret fields | AppConfig, errors, decisions, Clock and Rng values contain no password, key, recovery key, token, authorization code, credential blob or file content (technical-spec.md 5.2, 7.7) |
| RNG output | Exists only in the caller's buffer; support copies nothing elsewhere and logs nothing. Consumers that turn bytes into keys zeroize them (technical-spec.md 7.7) |
| Never logged | RNG output, fixed-seed value, config file text, values of config keys, stable-code context beyond key path and numeric bounds (technical-spec.md 4.4) |
| May be logged | Stable code, stable kind, key path token, numeric bound, revision or request identifiers supplied by callers |
| Error detail | Static tokens only; no raw provider text or free-form user text (technical-spec.md 4.3) |
| Debug | Secret-like values do not appear because no secret type is defined here; consumers' secret types redact themselves (technical-spec.md 4.4) |
| Feature gate | The fixed-seed RNG is compiled only under `test-util`; a CI check asserts a release build cannot construct it (technical-spec.md 4.1) |
| Zeroization | Not required in this crate; it holds no secret material (AGENTS.md spec rules) |

The log-capture test of technical-spec.md 4.4 applies to support error paths and Rng use.

---

## 10. External crates

| Crate | Role in unifs-support | Source |
| --- | --- | --- |
| serde | Typed config values and derives on AppConfig | technical-spec.md 3.3 |
| thiserror | `support::Error` | technical-spec.md 3.3 |
| proptest | Dev-dependency for range, retry and backoff properties | technical-spec.md 3.3 |
| cargo-nextest, cargo-llvm-cov | Test runner and coverage tooling, not crate dependencies | technical-spec.md 3.3 |

No TOML parser, `rand`, `getrandom`, `tokio`, `tracing`, `zeroize` or `secrecy` dependency is added here: file decoding belongs to `unifs-app` (Q1-A), OS entropy and clock adapters belong to `unifs-app`, and no secret or runtime type is owned by this crate. No other dependency without user approval (AGENTS.md).

---

## 11. Test plan

Ordered micro-features for TDD. Each begins with a failing test, verified for the right reason, and ends with fmt, clippy, nextest and the dependency-rule check for this crate. Layers follow technical-spec.md 14.

| # | Name | Spec section | Layer | Key cases including edges and failures |
| --- | --- | --- | --- | --- |
| 1 | clock_contract | 4.1, 6.4 | unit | now in bounds; stepped fake advances by one millisecond; out-of-range fake returns support.clock.invalid_timestamp / Bug; equal timestamps allowed |
| 2 | rng_fill_bytes | 4.2, 6.4 | unit, property | lengths zero, 16, 24, 32 and a large length; zero is a no-op; fixed-seed output reproducible; two instances with different seeds differ; entropy fake fails with support.rng.entropy_unavailable / Bug |
| 3 | rng_next_u64 | 4.2 | unit, property | Big-endian derivation from eight filled bytes; boundary values zero and all ones; repeats the fill_bytes failure mapping |
| 4 | error_kind_trait | 4.3, 7.2 | unit | Every current `types::Error` variant from specs/unifs-types.md 7.3 maps to Integrity or Bug; no other kind is returned; mapping independent of error display text |
| 5 | support_error_values | 5.2, 7.1 | unit, known-answer | Stable code strings from section 7.2 immutable; detail is static; context holds only key path and bounds; no file text in display or debug |
| 6 | config_defaults | 5.1 | known-answer | All 18 rows equal section 5.1 exactly, including initial argon2 values; fixture order matches row order |
| 7 | config_merge_unknown_keys | 6.1 | unit, property | Absent keys take defaults; supplied values override; unknown paths ignored; order of supply does not change result |
| 8 | config_range_validation | 5.1, 6.1, 7.2 | unit, property | For each row, value below and above the range rejected with support.config.out_of_range; wrong type rejected with invalid_type; failure carries the key path; no partial config returned |
| 9 | config_relation_validation | 6.1, 7.2 | unit | backoff_base greater than cap rejected; equal values accepted; zero retries accepted; keep_snapshots zero rejected |
| 10 | config_accessors_and_bounds | 4.5, 5.1 | unit | Every key path returns its merged value and type; argon2_bounds returns rows 1 to 3 exactly; AppConfig is shareable across threads |
| 11 | retry_transient_and_rate_limited | 6.2 | unit, property | Attempts zero through max_retries minus one retry; attempt at max_retries fails; RateLimited follows the same rule; decision never reads a clock |
| 12 | retry_special_kinds | 6.2, 10.4 | unit | AuthExpired and UserActionRequired surface; QuotaExceeded with retry-after waits and without fails; at max_retries QuotaExceeded fails; Integrity, Conflict, NotFound and Bug fail; no kind retries blindly |
| 13 | backoff_bound | 6.3, 4.5 | unit, property | Attempt zero equals base; doubling for successive attempts; cap reached and never exceeded from the attempt where doubling passes the cap onward; saturating arithmetic on a large attempt |
| 14 | jittered_delay | 6.3 | unit, property | Result inside inclusive zero-to-bound range with fixed seed; bound reachable; exact expected values for the fixed-seed fixture; Rng failure propagates |
| 15 | feature_and_log_gate | 9, 10 | security | Release build cannot construct the fixed-seed RNG; captured logs from all support error paths contain no seed, config value or secret-like string |

Coverage: 100% line coverage on validation, retry, backoff and Rng paths; at least 85% line coverage for the crate overall (technical-spec.md 14).

---

## 12. Fixtures

| Asset | Location | Purpose |
| --- | --- | --- |
| default_values.txt | crates/unifs-support/tests/fixtures/ | Ordered key-path and exact value lines for the 18 rows of section 5.1 |
| fixed_seed.txt | crates/unifs-support/tests/fixtures/ | Seed plus expected byte and 64-bit draw sequences; readable only by `test-util` tests |
| retry_table.txt | crates/unifs-support/tests/fixtures/ | One row per section 6.2 combination, including attempt boundaries and retry-after presence |

Test-only fakes: a stepped clock, a failing entropy source and a seeded byte source live in this crate's test configuration. Shared fake clock and RNG for other crates belong to `unifs-testkit` (technical-spec.md 3.1). No binary golden files exist for this crate (section 5.3).

---

## 13. Done criteria

- Every operation in sections 4.1 through 4.5 is implemented and reachable from the library root or documented public modules.
- All 15 micro-features in section 11 were written red first, now pass, and followed the TDD cycle in AGENTS.md.
- Failing tests were never weakened, skipped or deleted to obtain a green build.
- Workspace checks pass: cargo fmt, cargo clippy with warnings denied, cargo nextest, cargo deny, cargo audit, coverage at the section 11 floor, and the dependency-rules script.
- No `unwrap`, `expect` or `panic` outside tests; no `unsafe`; no I/O or runtime type in the crate.
- Release build has no `test-util` feature enabled; the gate in micro-feature 15 passes.
- Dependency manifest matches section 10 exactly.
- Spec is consistent with blueprint.md, technical-spec.md and specs/unifs-types.md.

---

## 14. Decision log

| Topic | Decision | Source |
| --- | --- | --- |
| Crate responsibility | Clock, Rng, error-kind trait, retry/backoff policy, configuration types | technical-spec.md 3.1 |
| Workspace dependency | Depends only on unifs-types; used by the listed engine crates and testkit | technical-spec.md 3.1; specs/unifs-types.md 2.1 |
| Injected time and randomness | Traits only; fixed-seed RNG behind test-util, never in release | technical-spec.md 4.1 |
| Error-kind trait location | Trait here, enum and mapping target in unifs-types | specs/unifs-types.md 7.3 |
| Stable kinds and no secret context | Nine kinds from technical-spec.md 4.3; context limited to safe tokens | technical-spec.md 4.3, 4.4 |
| Config defaults and bounds | Exact rows of section 5.1; argon2 values initial and benchmark-adjustable | technical-spec.md 4.5, 16 item 10 |
| Config file ownership | Support owns types, defaults, validation and merge; unifs-app reads and parses config.toml | user Q1-A, accepted by "ok" |
| Retry rules | Section 6.2 table from technical-spec.md 10.4 | technical-spec.md 10.4 |
| Backoff base and cap values | 500 ms and 60 s, exponential with full jitter | technical-spec.md 4.5 |
| Clock semantics | UTC timestamp at millisecond precision; no monotonic timer or sleeping here | default, not overruled |
| Rng surface | Byte filling plus derived big-endian 64-bit draw; exclusive access; no distributions | default, not overruled |
| Concrete adapters | OS CSPRNG and clock in unifs-app; fakes in test code and testkit | default, not overruled, from technical-spec.md 3.2 |
| Config error kind | UserActionRequired for local config problems; Bug for clock and entropy failures | default, not overruled |
| Attempt numbering | Zero for first try; retries while attempt is below max_retries | default, not overruled |
| Backoff math | Saturating bound from base and attempt capped at cap; delay is one draw modulo bound plus one | default, not overruled |
| QuotaExceeded bound | Wait only with retry-after and below max_retries, otherwise fail | default, not overruled |
| Merge rules | Absent keys default, present invalid values rejected, unknown keys ignored | default, not overruled |
| Unstated ranges | piece_size positive with alignment checked by storage; concurrency 1 to 64; max_retries 0 to 255; durations capped at one day; zstd 1 to 22; thumbnail edge 1 to 4096; snapshots 1 to 100; progress rate 1 to 1000 | default, not overruled |
| No local format or goldens | Config has no version field and unknown keys are ignored; format goldens stay with crypto and vault | default, not overruled |
| Test organization | 15 ordered unit, property, known-answer and security micro-features; defaults and fixed-seed fixtures as text | default, not overruled |
| Coverage floor | At least 85% line coverage overall per technical-spec.md 14; full line coverage on validation, retry, backoff and Rng paths | default, not overruled |
| Immutability and threading | Config and policy immutable and shareable; Rng requires exclusive access | default, not overruled |

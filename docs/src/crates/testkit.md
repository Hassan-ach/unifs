# testkit

## Purpose

`testkit` is the shared test support crate. It provides the provider contract suite, the inputs and report types that suite uses, a manual clock, fixed and failing RNGs, and a single-poll helper for futures that are expected to be ready.

It is not a production library: it has no runtime behaviour, no policy and no error catalog for users. It is a dev-dependency and must not appear on a normal dependency edge of any crate.

```mermaid
flowchart LR
    TK["testkit"] --> C["provider contract suite"]
    TK --> I["contract inputs and report types"]
    TK --> CLK["manual clock"]
    TK --> RNG["fixed and failing RNGs"]
    TK --> POLL["single-poll helper"]
    TK -.->|"not"| PROD["production library: no runtime behaviour,<br/>no policy, no user error catalog"]
```

## Position in the workspace

`testkit` depends on [`provider-api`](provider-api.md) (the factory, provider, upload, download and validation contracts), [`support`](support.md) (clock validation, `Clock`, `Rng`, and the `test_util` RNGs), [`types`](types.md) (error kinds), `md-5` for checksum comparisons and `thiserror` for the error enum (`crates/testkit/Cargo.toml:15-20`). `provider-local` is a dev-dependency, used only by its own tests.

Three crates use it as a dev-dependency:

- [`app`](app.md) and [`sync`](sync.md) enable `testkit/test-util`; they use the fixed RNG for deterministic identifiers, and `sync` also uses the failing RNG for entropy-failure paths.
- [`storage`](storage.md) uses it without the feature, for the manual clock.

Nothing depends on it at runtime. `scripts/check-dependency-rules.sh` rule 4 fails any workspace package with a normal dependency edge to `testkit`; the check runs `cargo tree --edges normal`, so dev-dependencies are allowed and normal or transitive ones are not. `testkit` is exempt from the rule as the package itself. See [Testing approach](../concepts/testing.md) and [provider-local](provider-local.md).

```mermaid
flowchart LR
    PA["provider-api"] --> TK["testkit"]
    SU["support"] --> TK
    TY["types"] --> TK
    TK -->|"dev-dependency, test-util"| APP["app"]
    TK -->|"dev-dependency, test-util"| SY["sync"]
    TK -->|"dev-dependency, no feature"| ST["storage"]
    TK -.->|"never a normal edge"| X["rule 4 in check-dependency-rules.sh"]
```

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    provider_api --> testkit
    support --> testkit
    types --> testkit
    provider_api["provider-api"]
    support["support"]
    testkit["testkit"]
    types["types"]
```

## Main types and traits

| Name | Rustdoc link | Role |
| --- | --- | --- |
| `run_provider_contract` | [fn.run_provider_contract.html](../api/testkit/fn.run_provider_contract.html) | Runs the 26 contract cases against one connected provider and returns the report. |
| `ContractInput` | [struct.ContractInput.html](../api/testkit/struct.ContractInput.html) | Inputs: factory, connected provider, credentials, name prefix and page cap. |
| `ContractReport` | [struct.ContractReport.html](../api/testkit/struct.ContractReport.html) | The case rows, in run order. |
| `CaseRow` | [struct.CaseRow.html](../api/testkit/struct.CaseRow.html) | One case: name, outcome, detail, and the expected and actual tokens. |
| `Outcome` | [enum.Outcome.html](../api/testkit/enum.Outcome.html) | `Passed` or `Failed`. |
| `Token` | [enum.Token.html](../api/testkit/enum.Token.html) | `Ok`, a stable provider `Code(&'static str)`, `Equal` or `Differ`. |
| `ManualClock` | [struct.ManualClock.html](../api/testkit/struct.ManualClock.html) | Shared settable clock implementing `support::Clock`; clones observe one instant. |
| `build_manual_clock` | [fn.build_manual_clock.html](../api/testkit/fn.build_manual_clock.html) | Creates a clock at a validated instant. |
| `clock_set`, `clock_advance` | [fn.clock_set.html](../api/testkit/fn.clock_set.html), [fn.clock_advance.html](../api/testkit/fn.clock_advance.html) | Replace or move the instant, rejecting out-of-range values. |
| `poll_once` | [fn.poll_once.html](../api/testkit/fn.poll_once.html) | Polls a boxed future once with a no-op waker; pending is an error. |
| `Error` | [enum.Error.html](../api/testkit/enum.Error.html) | `Pending`, `InputPrefix`, `InputPageCap { page_cap }`. |
| `kind_of` | [fn.kind_of.html](../api/testkit/fn.kind_of.html) | Maps every testkit error to `types::ErrorKind::Bug`. |
| `PREFIX_MAX_LEN`, `PAGE_CAP_MAX` | [constant.PREFIX_MAX_LEN.html](../api/testkit/constant.PREFIX_MAX_LEN.html), [constant.PAGE_CAP_MAX.html](../api/testkit/constant.PAGE_CAP_MAX.html) | Input limits, 16 bytes and 10 000. |
| `build_fixed_rng`, `build_failing_rng` | no rustdoc page (feature `test-util`) | Deterministic `FixedSeedRng` and always-failing `FailingRng` from `support::test_util`. |

The RNG builders and their types have no item pages because the API documentation is generated without `test-util`; they are exported only when that feature is on (`crates/testkit/src/lib.rs:7-8,16-17`).

```mermaid
classDiagram
    class ContractInput {
      factory
      provider
      credentials
      name prefix
      page cap
    }
    class ContractReport {
      rows
    }
    class CaseRow {
      name
      outcome
      detail
      expected
      actual
    }
    class Outcome {
      <<enumeration>>
      Passed
      Failed
    }
    class Token {
      <<enumeration>>
      Ok
      Code
      Equal
      Differ
    }
    class ManualClock
    class Error {
      <<enumeration>>
      Pending
      InputPrefix
      InputPageCap
    }
    ContractInput --> ContractReport : run_provider_contract
    ContractReport --> CaseRow
    CaseRow --> Outcome
    CaseRow --> Token
    ManualClock --> Error
```

## How it works

This shows the contract suite's path from `ContractInput` to `ContractReport`, with the independent helper types that tests use beside it.

```mermaid
flowchart TD
    subgraph suite["Contract suite"]
        input["ContractInput"] --> validate["validate_input"]
        validate --> run["run_provider_contract"]
        run --> ctx["Ctx"]
        ctx --> step["step! ordered cases"]
        step --> row["CaseRow"]
        row --> report["ContractReport"]
    end
    subgraph helpers["Test helpers"]
        clock["ManualClock"]
        rng["FixedSeedRng / FailingRng"]
        poll["poll_once"]
    end
```

### Preparing a run

The caller connects a provider first and passes the pieces separately: the factory, the connected `Box<dyn StorageProvider>`, the credential bytes and a name prefix. `run_provider_contract` validates the input and then runs the cases in a fixed order (`crates/testkit/src/contract/mod.rs:91-188`).

Input rules are checked before any provider call and in this order (`crates/testkit/src/input.rs:28-39`):

1. The prefix must be 1 to 16 bytes of ASCII letters, digits, `.`, `_` or `-`.
2. The page cap must be 1 to 10 000.

### The cases

A local `Ctx` carries the state the cases share: the factory, the provider, credentials, the prefix, the three location ids, the finished objects by name, the observed alignment and range-read support, the duplicate payloads, the deleted ids and the restored provider.

| Order | Case | What it asserts |
| --- | --- | --- |
| 1 | `identify` | `factory.identify()` is `ProviderId::Gdrive`. |
| 2 | `capabilities` | Capabilities validate; alignment is non-zero and the checksum algorithm is MD5. |
| 3 | `account_info` | The display identifier is valid and recorded. |
| 4 | `restore` | `factory.restore` yields the same display identifier as the connected provider. |
| 5–7 | `ensure_data`, `ensure_vault`, `ensure_recovery` | `ensure_location` is idempotent for a kind and returns a different id per kind. |
| 8–10 | `upload_empty`, `upload_short`, `upload_hidden` | Zero-byte and three-byte uploads finish, stat, read back and match their MD5; an unfinished session is invisible to `find_by_name`. |
| 11–13 | `resume_partial`, `resume_bad_offset`, `finish_incomplete` | A resumed upload reports the confirmed offset, survives a second `resume_upload` through the restored provider, and a wrong offset or an early `finish` fails with the documented code and context. |
| 14–17 | `download_full`, `download_range`, `download_missing`, `stat_missing` | Full read returns the payload; range reads return the window and an empty tail; missing ids report the not-found codes. |
| 18–20 | `find_duplicates`, `list_pages`, `list_missing_location` | Two objects with the same name are both found, a page walk with page size 1 yields every finished id, and a missing location is refused. |
| 21–22 | `delete_one`, `delete_missing` | Deleting one duplicate keeps the survivor readable; a second delete reports not found. |
| 23–25 | `cancel_send`, `cancel_read`, `cancel_list` | A pre-set `CancelFlag` fails the operation with `provider.cancelled`; the cancelled send stores nothing, and the later uncancelled call still works. |
| 26 | `cleanup` | Deletes every finished object it still owns and checks that all suite names are gone. |

### Dependencies between cases

Each case is invoked through a `step!` macro with the indexes it depends on. A case runs only when every dependency row already has outcome `Passed`; otherwise the row is built with `CaseRow::skipped` (`crates/testkit/src/contract/mod.rs:112-123`).

```mermaid
flowchart LR
    ensure_data["5 ensure_data"] --> upload_empty["8 upload_empty"]
    ensure_data --> upload_short["9 upload_short"]
    ensure_data --> upload_hidden["10 upload_hidden"]
    restore["4 restore"] --> resume_partial["11 resume_partial"]
    capabilities["2 capabilities"] --> resume_partial
    ensure_data --> resume_partial
    capabilities --> resume_bad_offset["12 resume_bad_offset"]
    ensure_data --> resume_bad_offset
    ensure_data --> finish_incomplete["13 finish_incomplete"]
    upload_short --> download_full["14 download_full"]
    capabilities --> download_range["15 download_range"]
    upload_short --> download_range
    ensure_data --> find_duplicates["18 find_duplicates"]
    ensure_data --> list_pages["19 list_pages"]
    ensure_data --> list_missing_location["20 list_missing_location"]
    find_duplicates --> delete_one["21 delete_one"]
    ensure_data --> delete_one
    delete_one --> delete_missing["22 delete_missing"]
    ensure_data --> cancel_send["23 cancel_send"]
    upload_short --> cancel_read["24 cancel_read"]
    ensure_data --> cancel_read
    ensure_data --> cancel_list["25 cancel_list"]
```

The result is always 26 rows. Order and count are part of the contract; the tests assert both.

### Reading the report

The suite never asserts. Every observation becomes a `CaseRow` with a stable detail word, so a caller can distinguish a transport failure from a value mismatch:

- `code` with `Token::Code(..)` — the provider returned an error, or returned `Ok` where an error was required.
- `time`, `name`, `size`, `bytes`, `checksum`, `context`, `id`, `count`, `hidden`, `order`, `missing_id`, `page_cap` with `Token::Equal` or `Token::Differ` — a value disagreed.
- `ok` with `Token::Ok` on both sides — the case passed.
- `skipped_dependency` — a dependency did not pass; the row is `Failed`.

The cases run in the order listed, each against the same provider. The suite leaves the three locations behind and removes the objects it created, so the same account can be reused for another run with a different prefix.

## Key design decisions

- **Results are data, not assertions.** `run_provider_contract` returns a `ContractReport`, and each test decides which rows must pass or fail. One provider run therefore checks both the healthy path and the deliberate failure paths.
- **Skipped is represented as failed.** `Outcome` has no `Skipped` variant; `CaseRow::skipped` sets `Failed` with detail `skipped_dependency` (`crates/testkit/src/report.rs:52-60`). A missing dependency can never look like success.
- **Fixed order with declared dependencies.** The dependency list is explicit per case instead of being implied by the sequence, so a case can be moved without silently changing what it assumes.
- **Bounded reads.** `read_full` stops once it has more than `max_bytes` and returns what it read instead of growing without limit (`crates/testkit/src/contract/support.rs:87-104`), so a provider that streams forever fails the case instead of exhausting memory.
- **Deterministic payloads.** Upload payloads are `i % 251`, resume payloads are generated from the piece offset, and the resume cases derive from the reported alignment (`crates/testkit/src/contract/support.rs:106-108`, `crates/testkit/src/contract/upload.rs:120-141`). No randomness and no wall clock are involved.
- **Named failure detail words.** Each check reports a fixed word rather than a formatted message, which keeps the rows comparable across providers and languages.
- **Credentials are redacted in `Debug`.** `ContractInput` renders `[redacted]` for the credential bytes (`crates/testkit/src/input.rs:41-51`), and the error text holds only a code and a detail word, so neither can leak a credential.
- **Test inputs are bugs, not user errors.** All `testkit::Error` variants map to `ErrorKind::Bug` through `kind_of`, because a bad prefix, a bad page cap or a pending mock future is a mistake in the test code.
- **The manual clock is shared state.** Clones share an `Arc<Mutex<i64>>`, and every mutation validates the instant, so a rejected `set` or `advance` leaves the clock unchanged.
- **`poll_once` never blocks.** A no-op waker and one poll are enough for the mock providers, whose futures are immediately ready; a future that is not ready is reported as `testkit.contract.pending` rather than hanging a test.

```mermaid
flowchart LR
    D1["results are data"] --> P1["each test decides which rows must pass"]
    D2["skipped is failed"] --> P2["missing dependency never looks like success"]
    D4["bounded reads"] --> P4["endless stream fails instead of exhausting memory"]
    D5["deterministic payloads"] --> P5["no randomness, no wall clock"]
    D6["named detail words"] --> P6["rows comparable across providers"]
    D7["manual clock is shared"] --> P7["clones observe one validated instant"]
```

## Errors

| Error | Code | Detail | Cause |
| --- | --- | --- | --- |
| `Error::Pending` | `testkit.contract.pending` | `pending` | `poll_once` polled a future that was not ready. |
| `Error::InputPrefix` | `testkit.input.invalid` | `prefix` | Prefix empty, longer than 16 bytes, or containing a byte outside the accepted set. |
| `Error::InputPageCap { page_cap }` | `testkit.input.invalid` | `page_cap` | Page cap 0 or above 10 000; `Display` includes the rejected number. |

```mermaid
flowchart TD
    E["testkit::Error"] --> P["Pending<br/>testkit.contract.pending"]
    E --> IP["InputPrefix<br/>testkit.input.invalid prefix"]
    E --> IC["InputPageCap<br/>testkit.input.invalid page_cap"]
    CLK["clock operations"] --> SE["support::Error<br/>support.clock.invalid_timestamp"]
    PRV["provider failures"] --> TOK["recorded as Token::Code rows,<br/>not converted"]
```

`Display` and `Debug` print the code and the detail word; for `InputPageCap` the rejected number follows the detail. `run_provider_contract` returns `Err` only for these input errors; every provider failure is recorded as a row.

Clock operations return `support::Error` instead of `testkit::Error`, with the code `support.clock.invalid_timestamp`. Provider errors are not converted: the suite copies the provider's own stable code into `Token::Code`, which is why the expected codes appear as string literals in the cases.

## Configuration and features

One Cargo feature: `test-util`, forwarded to `support/test-util` (`crates/testkit/Cargo.toml:25-26`). It gates the `rng` module and the exports `build_fixed_rng`, `build_failing_rng`, `FailingRng` and `FixedSeedRng`. The `fixed_rng` and `failing_rng` test targets declare `required-features = ["test-util"]`, so they are skipped without it.

Tunable inputs are fields of `ContractInput` and constants of the crate:

- `prefix`: 1 to 16 bytes, `PREFIX_MAX_LEN`.
- `page_cap`: 1 to 10 000, `PAGE_CAP_MAX`; it counts pages, and `list_pages` always requests page size 1.
- No configuration file, no environment variable and no filesystem access in the crate itself.

```mermaid
flowchart LR
    F["Cargo feature test-util"] -->|"forwards"| SF["support/test-util"]
    F --> G["gates rng module: build_fixed_rng,<br/>build_failing_rng, FixedSeedRng, FailingRng"]
    G --> T["test targets fixed_rng, failing_rng<br/>required-features"]
    CI["ContractInput fields"] --> L["prefix 1..16 bytes, page_cap 1..10000"]
```

## Testing

The crate's own tests are its consumers. All of them are integration tests in `crates/testkit/tests`; there are no `#[cfg(test)]` modules.

- `contract_identity`, `contract_ensure`, `contract_upload`, `contract_resume`, `contract_download`, `contract_duplicates_and_list`, `contract_delete`, `contract_cancel`, `contract_cleanup_and_redaction`, `contract_both_configs` and `contract_input` run the suite against `provider-local`'s `build_factory` under different configurations (alignment 262 144 or 1, range reads on or off, three quota shapes) and assert individual rows by index.
- `contract_failures` wraps the mock in two ways. `Quirk` injects one named defect at a time (all operations failing, send failing, a finish without a checksum, a stat that disagrees on time, name or size, unsorted find results, drifting ensure ids, zero alignment, fabricated find results, wrong reads, failing delete, resume, list, wrong confirmed offset). `Op`/`OpConfig` fail one operation from the n-th call onward and assert which case first sees it.
- `manual_clock`, `poll_once`, `fixed_rng` and `failing_rng` cover the helpers, including concurrency on clock clones, the rejected out-of-range instants, the one-poll rule and the RNG streams.
- `feature_gate` builds a temporary package against this crate with `cargo check` to prove the RNG builders are unavailable without `test-util` and the manual clock stays available.
- `dependency_rules` runs the real `scripts/check-dependency-rules.sh` against temporary workspaces. It asserts that a normal edge to `testkit` fails with rule 4, a dev edge passes, an unreadable manifest and an uninspectable package fail the script, and this repository passes.

Helpers live in `crates/testkit/tests/common/mod.rs`: `TestHost` (an `AuthHost` that counts `open_url` calls), `block_on` (polls once and panics on pending), `connect`/`connect_config`/`connect_off` to build a factory and an authorized account, `contract_input` to assemble a `ContractInput`, `run_contract` to run the suite, and `FauxMode`/`FauxProvider`/`FauxRestoreFactory` to wrap a provider and change one behaviour (a different restored display identifier, an endless read, a wrong resume offset).

Fixtures: `crates/testkit/tests/fixtures/checksum_vectors.txt` holds the empty and `abc` MD5 digests; `fixed_rng` reads `crates/support/tests/fixtures/fixed_seed.txt`.

```mermaid
flowchart TD
    T["cargo nextest run -p testkit"] --> C["contract_*: suite against provider-local<br/>different alignments, ranges, quotas"]
    T --> F["contract_failures: Quirk and Op wrappers"]
    T --> H["manual_clock, poll_once, fixed_rng, failing_rng"]
    T --> G["feature_gate: RNG builders gated"]
    T --> D["dependency_rules: rule 4 normal vs dev edge"]
    C --> S["tests/common: TestHost, connect,<br/>run_contract, FauxMode"]
```

Run:

```sh
cargo nextest run -p testkit
cargo nextest run -p testkit --features test-util
```

## Gotchas

- **`identify` hard-codes Google Drive.** The first case passes only for `ProviderId::Gdrive` (`crates/testkit/src/contract/identity.rs:9-15`). `provider-local`'s `build_factory` reports Gdrive, which is why the suite passes in these tests; the dev factory from `build_dev_factory` reports `ProviderId::Local` and would fail that case unchanged.
- **Nothing else calls the suite.** Outside this crate the only consumers use the clock, RNGs and `poll_once`; `run_provider_contract` currently runs only in testkit's own tests.
- **A skipped row is a failed row.** Filter on `detail == "skipped_dependency"` when the difference matters; `Outcome::Failed` alone cannot distinguish it.
- **`page_cap` counts pages, not items.** `list_pages` requests page size 1, so a provider returning one item per page needs a cap at least as large as the number of finished objects; a smaller cap fails the row with detail `page_cap` even when the provider is correct.
- **The prefix must be unique per concurrent run.** Object names are `<prefix>-<suffix>` with fixed suffixes, and `cleanup` deletes by those names. Two runs sharing a prefix and an account will delete each other's objects.
- **Cleanup keeps the locations.** It deletes the finished objects and then checks that the suite names are gone; the data, vault and recovery locations stay, and a case that failed before recording its id can leave an object behind.
- **`read_full` returns over the limit instead of failing.** It stops after the first chunk that pushes the buffer past `max_bytes` and returns the bytes, so callers compare the result rather than relying on a size error.
- **Two error types.** The clock builders return `support::Error`; `poll_once` returns `testkit::Error`. Code written against one does not accept the other.
- **`poll_once` assumes readiness.** It is correct for the mock providers and wrong for anything that needs to be woken; a network-backed provider under this helper reports `testkit.contract.pending`.
- **A report is not comparable as a whole.** `CaseRow` implements `PartialEq`, `ContractReport` does not; compare `report.rows`.
- **The error text is the identifier.** `Display` and `Debug` are the same `code detail` string, and several tests match on that exact text; keep the words stable.

```mermaid
flowchart LR
    A["identify hard-codes Gdrive"] --> A1["provider-local dev factory would fail"]
    B["page_cap counts pages"] --> B1["page size 1 needs a cap at least the item count"]
    C["shared prefix and account"] --> C1["concurrent runs delete each other's objects"]
    D["cleanup keeps locations"] --> D1["a failed case can leave an object"]
    E["read_full returns over the limit"] --> E1["callers compare the result"]
    F["CaseRow PartialEq, ContractReport not"] --> F1["compare report.rows"]
```

# provider-local

## Purpose

`provider-local` is an in-memory provider with fault injection. It implements the `provider-api` traits without a network, a real account or Google Drive, and it can persist its state to a directory for manual development runs. The production implementation is [provider-gdrive](provider-gdrive.md).

It is a development and test provider. Normal production wiring uses Google Drive; debug builds may enable `dev-local-provider`.

```mermaid
flowchart LR
    API["provider-api traits"] --> PL["provider-local"]
    PL --> MEM["in-memory accounts and objects"]
    PL --> FAULT["fault injection: 429, revoked token, duplicates"]
    PL --> PERSIST["optional dev persistence to a directory"]
    PROD["provider-gdrive"] -.->|"production implementation"| API
```

## Position in the workspace

The crate depends on [`provider-api`](provider-api.md) for the traits, rules, validators and errors; on [`crypto`](crypto.md) for the encrypted container used by the dev object store; on [`types`](types.md) for provider ids, keys and timestamps; on [`support`](support.md) for `Clock` and `Rng`; and on `md-5` and `time` for checksums and formatted timestamps.

It is used by:

- [`app`](app.md), which declares it as a normal dependency and constructs one only in `crates/app/tests`;
- [`storage`](storage.md), [`sync`](sync.md), [`testkit`](testkit.md) and [`ui-cli`](ui-cli.md), as a dev-dependency, where the pipelines and the contract suite run against it and the CLI test harness uses the persisted dev factory;
- [`daemon`](daemon.md) only through `app`: its `dev-local-provider` feature forwards to `app/dev-local-provider`, and it has no direct dependency on this crate.

`scripts/check-dependency-rules.sh` treats it as a provider implementation: an engine crate that depends on it fails the check. The script's engine list excludes `app`, which is why the normal dependency above passes.

The reason it exists is test control. A real account cannot produce a 429 at a chosen call, a revoked token in the middle of an upload, or two objects with the same name; this provider can.

```mermaid
flowchart LR
    PL["provider-local"] -->|"normal dependency, used only in app tests"| APP["app"]
    PL -->|"dev-dependency"| ST["storage"]
    PL -->|"dev-dependency"| SY["sync"]
    PL -->|"dev-dependency"| TK["testkit"]
    PL -->|"dev-dependency"| CLI["ui-cli"]
    DAEMON["daemon"] -->|"through app: dev-local-provider"| APP
```

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    crypto --> provider_local
    provider_api --> provider_local
    support --> provider_local
    types --> provider_local
    provider_local --> app
    app["app"]
    crypto["crypto"]
    provider_api["provider-api"]
    provider_local["provider-local"]
    support["support"]
    types["types"]
```

## Main types and traits

| Name | Rustdoc link | Role |
| --- | --- | --- |
| `MockFactory` | [struct.MockFactory.html](../api/provider_local/struct.MockFactory.html) | Shared provider state behind `Arc<Mutex<..>>`; implements `ProviderFactory`. |
| `build_factory` | [fn.build_factory.html](../api/provider_local/fn.build_factory.html) | In-memory factory identified as `ProviderId::Gdrive`; no persistence, no delay. |
| `build_dev_factory` | [fn.build_dev_factory.html](../api/provider_local/fn.build_dev_factory.html) | Persisted factory at a root directory, identified as `ProviderId::Local`. |
| `build_dev_factory_with_reporter` | [fn.build_dev_factory_with_reporter.html](../api/provider_local/fn.build_dev_factory_with_reporter.html) | Same as `build_dev_factory` plus a `PersistReporter`. |
| `PersistReporter` | [trait.PersistReporter.html](../api/provider_local/trait.PersistReporter.html) | Receives persistence problem messages. |
| `Sleeper` | [trait.Sleeper.html](../api/provider_local/trait.Sleeper.html) | Async sleep port used by the authorize delay. |
| `STATE_FILE_NAME` | [constant.STATE_FILE_NAME.html](../api/provider_local/constant.STATE_FILE_NAME.html) | `"local-state"`, the dev state file inside the root. |
| `AUTHORIZE_CANCEL_POLL_MS` | [constant.AUTHORIZE_CANCEL_POLL_MS.html](../api/provider_local/constant.AUTHORIZE_CANCEL_POLL_MS.html) | 1000 ms; the longest sleep chunk while waiting in `authorize`. |
| `MockFactory::account_count` | [struct.MockFactory.html#method.account_count](../api/provider_local/struct.MockFactory.html#method.account_count) | Number of accounts currently in the state. |
| `MockFactory::persist_error` | [struct.MockFactory.html#method.persist_error](../api/provider_local/struct.MockFactory.html#method.persist_error) | Last persistence failure, or `None`. |
| `MockFactory::arm_failure` | [struct.MockFactory.html#method.arm_failure](../api/provider_local/struct.MockFactory.html#method.arm_failure) | Arms one error on the next call of an operation. |
| `MockFactory::arm_failure_after` | [struct.MockFactory.html#method.arm_failure_after](../api/provider_local/struct.MockFactory.html#method.arm_failure_after) | Arms an error after `skip` successful calls, then keeps failing. |
| `MockFactory::arm_fail_after_upload` | [struct.MockFactory.html#method.arm_fail_after_upload](../api/provider_local/struct.MockFactory.html#method.arm_fail_after_upload) | Simulates a transfer that stops after `n` accepted bytes. |
| `MockFactory::arm_fail_after_download` | [struct.MockFactory.html#method.arm_fail_after_download](../api/provider_local/struct.MockFactory.html#method.arm_fail_after_download) | Simulates a download body that stops after `n` bytes. |
| `MockFactory::insert_folder` | [struct.MockFactory.html#method.insert_folder](../api/provider_local/struct.MockFactory.html#method.insert_folder) | Creates a folder out of band, with a chosen creation time. |
| `MockFactory::modify_object` | [struct.MockFactory.html#method.modify_object](../api/provider_local/struct.MockFactory.html#method.modify_object) | Replaces an object's bytes as another client would. |
| `MockFactory::delete_external` | [struct.MockFactory.html#method.delete_external](../api/provider_local/struct.MockFactory.html#method.delete_external) | Deletes an object as another client would. |
| `MockFactory::set_created_at` | [struct.MockFactory.html#method.set_created_at](../api/provider_local/struct.MockFactory.html#method.set_created_at) | Rewrites only the creation time. |
| `MockFactory::drop_session` | [struct.MockFactory.html#method.drop_session](../api/provider_local/struct.MockFactory.html#method.drop_session) | Removes an upload session and its staging blob. |
| `MockFactory::set_quota` | [struct.MockFactory.html#method.set_quota](../api/provider_local/struct.MockFactory.html#method.set_quota) | Changes the quota and pins the current object usage. |
| `MockFactory::download_opens` | [struct.MockFactory.html#method.download_opens](../api/provider_local/struct.MockFactory.html#method.download_opens) | Every `(object id, range)` passed to a successful `open_download`. |

The provider itself is a private `MockProvider` per account, with private `MockUploadSession` and `MockDownloadBody` values. Tests and the dev composition root use the public surface above; the private types have no rustdoc pages.

```mermaid
classDiagram
    class MockFactory {
      +build_factory()
      +build_dev_factory()
      +arm_failure()
      +insert_folder()
      +set_quota()
    }
    class MockProvider
    class MockUploadSession
    class MockDownloadBody
    class PersistReporter {
      <<interface>>
    }
    class Sleeper {
      <<interface>>
    }
    MockFactory --> MockProvider : authorize
    MockProvider --> MockUploadSession
    MockProvider --> MockDownloadBody
    MockFactory --> PersistReporter
    MockFactory --> Sleeper
```

## How it works

The diagram shows the one shared factory state, the values that use it, and the store, fault arms and state file it owns.

```mermaid
flowchart LR
    Build["build_factory / build_dev_factory"]
    Factory["MockFactory"]
    State["FactoryState"]
    Provider["MockProvider"]
    Session["MockUploadSession"]
    Body["MockDownloadBody"]
    Store["ObjectStore"]
    Arm["Arm"]
    File["state file"]

    Build --> Factory
    Factory -->|"one shared mutex"| State
    Factory -->|"authorize"| Provider
    Provider -->|"begin_upload / resume_upload"| Session
    Provider -->|"open_download"| Body
    State -->|"store"| Store
    State -->|"armed faults"| Arm
    State -->|"persist path"| File
    Provider -->|"lock()"| State
    Session -->|"lock()"| State
    Body -->|"lock()"| State
```

### Factory state

`MockFactory` holds one `Arc<Mutex<FactoryState>>` and a `ProviderId`. Cloning the factory shares the same state and the same accounts. `FactoryState` holds the clock, the configured alignment and range support, the initial quota, the account counter, the accounts, the optional authorize fault and delay, the optional persistence path, the optional object store, the last persistence failure and the reporter.

`MockFactory::lock` returns a `StateGuard`. A guard that is borrowed mutably marks itself dirty; when a persistence path is set, dropping the guard encodes and writes the state file. This is the only state write path.

### Construction

`build_factory` validates the alignment, stores the clock, alignment, range support and initial quota, and identifies as `ProviderId::Gdrive`. It sets no persistence path and no sleeper.

`build_dev_factory` does the same, then creates the root directory, renames a legacy `mock-state` file to `local-state` when only the legacy name exists, opens the object store, reads and decodes the state file, and restores the account counter and accounts. It identifies as `ProviderId::Local`. `build_dev_factory_with_reporter` is the same function with a caller-supplied reporter.

### Authorize

1. If an authorize delay is configured, wait for it in chunks of at most `AUTHORIZE_CANCEL_POLL_MS` against the host clock, returning `provider.cancelled` as soon as the flag is set.
2. Lock the state and return `provider.cancelled` again if the flag is set.
3. Take a pending authorize fault, if any, and return its error without creating an account.
4. Read the host clock once. A failing clock returns `provider.internal` and creates nothing.
5. Create account number `N + 1` with credentials `[1, (N + 1) as 8-byte big-endian]`, display identifier `user-{N + 1}@mock.local`, and copies of the factory's alignment, range support and initial quota. The first account is number 1.
6. Return the account, its credentials and a `MockProvider` for it.

`open_url` is never called; a test host records zero browser opens for a successful authorize.

### Locations

`ensure_location(kind)` creates the folder `unifs` when it is missing, then the folder named `data`, `vault` or `recovery` under it, and returns the earliest-created folder with that name. Ties are ordered by name, then id.

Folders and files are objects in one per-account list with an optional parent. Ids are `m1`, `m2`, ... from a per-account counter, so ids depend on the order of calls: the first `ensure_location` creates the root `m1` and the kind folder `m2`.

A duplicate folder is not an error and is not deleted. If an older folder with the same name is inserted out of band, `ensure_location` returns it and the newer one stays.

### Upload

```mermaid
flowchart TD
    A["begin_upload"] --> A1["validate name and MIME, location is a folder"]
    A1 --> A2["armed fault, quota check against the declared total"]
    A2 --> A3["17-byte token, empty staging blob, session at offset 0"]
    A3 --> B["send_piece"]
    B --> B1["cancel, revoked, piece rules, offset equals confirmed"]
    B1 --> B2["armed fault, quota, fail-after limit"]
    B2 -->|limit crossed| X["store the aligned prefix, clear the limit, provider.transient"]
    B2 -->|ok| B3["append the piece, rewrite the staging blob, return the confirmed offset"]
    B3 --> C["finish"]
    C --> C1["confirmed equals total, MD5, create the file with a clock stamp"]
    C1 --> C2["promote the staging blob, remove the session"]
```

1. `begin_upload` re-validates the name and MIME type, requires the location to be an existing folder, applies the armed fault, checks the declared total against the quota, allocates a 17-byte token `[1, account, session]`, writes an empty staging blob when a store exists, and records the session with confirmed offset 0.
2. `send_piece` checks the cancel flag, the revoked flag, the piece rules, then `offset == confirmed`, then the armed fault, then the quota, then the fail-after limit.
3. On success it appends the piece to the session buffer, rewrites the staging blob, and returns the new confirmed offset.
4. `finish` requires `confirmed == total_size`, computes the MD5 of the buffered bytes, creates the file object with a clock stamp, promotes the staging blob to the object path, and removes the session.

A quota check adds the declared total to the reported used bytes and compares the sum with a finite total. A quota lowered after `begin_upload` therefore rejects `send_piece` and leaves the offset unchanged.

When a `fail_after_upload` limit would be crossed, the provider stores the largest aligned prefix that fits and returns `provider.transient`. The limit is cleared, `confirmed_offset` reports the stored prefix, and a retry from that offset completes the object. This is how the mock models a connection that drops mid-piece.

### Download

```mermaid
flowchart TD
    A["open_download"] --> B["build Capabilities, call download_plan"]
    B --> C["record in download_opens, attach fail_after_download"]
    C --> D["read_chunk"]
    D --> E["cancel, revoked, chunk size, armed fault"]
    E --> F{"sticky short flag set?"}
    F -->|yes| X["provider.download.short"]
    F -->|no| G["read the plan window from object bytes or the store"]
    G -->|object missing or shrunken| Y["set the short flag, provider.download.short"]
    G --> H["advance position, return the chunk"]
```

`open_download` requires the object id, builds `Capabilities` from the account, applies `download_plan`, records the pair in `download_opens`, and attaches the pending `fail_after_download` limit to the body. Taking the limit at open means it applies to exactly one body.

`read_chunk` checks the cancel flag, the revoked flag, `validate_chunk_size` and the armed fault, then returns bytes from the plan window. `DownloadPlan::Empty` returns an empty vector.

If the object disappears or shrinks below the plan, the body returns `provider.download.short` and sets a sticky flag; every later read on that body returns the same error. A fresh open computes a new plan.

### Find and list

`find_by_name` requires a folder location and returns every child with that name, sorted by creation time, then name, then id, through `validate_find_result`.

`list_page` validates the request, requires a folder, sorts the children by the same key, and interprets the token as a skip offset. Only tokens this account issued are accepted; anything else, including `"0"`, returns `provider.internal`. A token can be used more than once and returns the same page. A page size larger than the remaining children returns the rest with no next token.

### Delete and revoke

`delete_object` removes the metadata entry first and the blob second. A crash between the two leaves an orphan blob, which is harmless; the reverse order would leave metadata pointing at a missing blob. The ordering is at `crates/provider-local/src/provider.rs:337-340`.

`revoke` sets a per-account flag. Every other operation, including `capabilities` and `confirmed_offset`, then returns `provider.auth.expired` while objects and sessions stay registered. A second `revoke` succeeds. `restore` still returns a provider for a revoked account, and that provider is already expired.

### Persistence

The dev state file holds metadata only, in the `UMOL` format at version 2: accounts, credentials, quota and pin, the object counter, objects with their stamps and checksums, the session counter, and sessions with their tokens and confirmed offsets. Object bytes live in separate encrypted blobs.

Decoding validates display identifiers, credentials, object names and timestamps, bounds every count by the remaining input, rejects trailing bytes, rejects duplicate account numbers, and rejects an account number above the stored counter. A structural failure discards the whole state and starts an empty mock. A missing object blob skips only that object; a missing staging blob skips only that session. Both counts are reported.

Version 1 of the metadata format restores without sessions. The older `UMCK` format, which inlined object bytes, is not decoded at runtime; a file with that magic is treated as unsupported and discarded, which a test pins.

The state file is rewritten from `StateGuard::drop` on every mutable borrow, still holding the mutex. In the dev factory, read-only calls such as `capabilities`, `account_info` and `stat` take the guard mutably, so they rewrite the file too.

### Dev object store

The store lives under the root:

- `object.key`: 32 raw key bytes, generated from the injected RNG on first open, written atomically, mode `0600` on Unix, reused afterwards;
- `objects/<hex object id>.unfc`: one encrypted container per file;
- `objects/.staging/<hex token>.unfc`: one encrypted container per open upload session.

Each container is written with `crypto::encrypt_container` using content type `File`, key version 1, 64 KiB segments, the fixed binding id `[7; 16]` and binding number 1. The provider does not mirror the folder tree on disk: each file is named after its hex object id, and each staging blob after its hex upload token.

Writes go to a temporary path and are renamed, so a crash does not leave a half-written blob at the final path. `promote_staging` renames the staging container to the object path without re-encryption. `read_range` reads the header, decrypts only the segments covering the requested plaintext range, and returns the exact slice.

### Fault injection

`arm_failure(credentials, operation, code, retry_after_ms)` stores one error for the next call of that operation on that account. `arm_failure_after(..., skip)` lets `skip` calls pass and then fails persistently. Authorize faults live on the factory, because no account exists yet; arming one requires credentials this factory issued.

Every `(operation, code)` pair is checked against a fixed allow-list in `crates/provider-local/src/faults.rs`. An unknown operation or a code that the operation cannot produce is refused with `provider.internal`, so a test cannot arm an impossible failure. The armed error fires after the cancel, revoke and request-validation checks and before the operation changes state, so for example an armed `send_piece` failure leaves the confirmed offset unchanged.

The transfer limits are separate: `arm_fail_after_upload(n)` and `arm_fail_after_download(n)` model a transfer cut at a byte count, not a specific error.

Out-of-band changes (`insert_folder`, `modify_object`, `delete_external`, `set_created_at`, `drop_session`, `set_quota`) model another client or the user editing the drive directly.

## Key design decisions

**One mutex for the whole factory.** Every operation takes the same lock, so an operation is atomic with respect to every other operation and to the persisted snapshot. The cost is that a slow disk blocks unrelated accounts (see Gotchas).

**All provider futures are immediately ready.** Every method computes its result under the lock and returns `ready(..)`, a boxed `std::future::ready`. Tests poll once and never need a runtime. `authorize` is the one exception: with a delay configured it awaits the injected `Sleeper`.

**Cancellation is checked before any state change.** `send_piece`, `read_chunk` and `list_page` test the flag first, so a cancelled call cannot advance an offset or consume a page.

**Faults are allow-listed per operation.** The mock refuses a fault combination the real provider could not produce. This keeps tests honest instead of teaching the app to handle impossible errors.

**Dev persistence is metadata plus encrypted blobs.** The state file stays small and does not contain file bytes; the blobs exercise the same container format the real storage path uses. Sessions are persisted with their staging blob so an interrupted upload survives a restart.

**Persistence is triggered from the guard's `Drop`.** There is one write path and no call site can forget to save. The known cost is that any mutable borrow writes, including read-only operations.

**Metadata is removed before the blob on delete.** A crash can leave an orphaned blob, which is harmless, instead of metadata that points at a missing blob.

**The dev key is separate from the Vault Key.** Object blobs are encrypted with a random key stored beside them, so the dev store does not depend on an unlocked vault and the key is never the Vault Key or a logged value.

**Two identities, one implementation.** `build_factory` reports `ProviderId::Gdrive`; the dev constructor reports `ProviderId::Local`. App tests use the first, so the app sees the Google Drive identity; the dev composition root uses the second, and pairs it with the local database.

**Upload failure stores an aligned prefix.** A simulated transfer cut leaves a legal resumed state, so the real resume path is exercised rather than a clean failure.

```mermaid
flowchart LR
    D1["one mutex for the factory"] --> P1["operations atomic with the snapshot"]
    D2["futures immediately ready"] --> P2["tests poll once, no runtime"]
    D3["faults allow-listed"] --> P3["impossible errors cannot be armed"]
    D4["metadata plus encrypted blobs"] --> P4["small state file, real container format"]
    D5["persist on guard Drop"] --> P5["one write path, read-only calls also write"]
    D6["metadata removed before blob"] --> P6["crash leaves a harmless orphan blob"]
```

## Errors

The crate defines no error codes. Every error is a `provider_api::Error` from the shared catalog.

Factory constructors return `provider.capabilities.alignment` for a zero alignment, and `provider.internal` when the root cannot be created or migrated or the object store cannot be opened.

Operations return the catalog codes their rules require:

- `provider.auth.expired` when the account is revoked;
- `provider.location.not_found` when a location id is not a folder;
- `provider.stat.not_found`, `provider.delete.not_found` and `provider.download.not_found` for missing objects;
- `provider.upload.session_missing` for an unknown, dropped or finished session;
- `provider.upload.piece_rule`, `provider.upload.offset_mismatch` and `provider.upload.incomplete` for upload violations;
- `provider.quota_exceeded` when the declared total or a send exceeds a finite quota;
- `provider.download.range_unsupported`, `provider.download.range_empty` and `provider.download.chunk_size` for download requests;
- `provider.download.short` for an object that vanished or shrank under an open body;
- `provider.list.page_size`, `provider.list.page_token.too_long`, `provider.list.page_too_large` and `provider.list.duplicate_id` for pages;
- `provider.cancelled` when the caller's flag is set.

Control methods return `provider.credentials.rejected` for credentials this factory did not issue, `provider.stat.not_found` for an unknown object or parent, `provider.object_info.timestamp` for a creation string longer than 64 bytes, `provider.upload.session_missing` for an unknown token, and `provider.internal` for an invalid arm, a poisoned state lock or an impossible internal state.

Persistence failures are not returned as errors. A provider call succeeds even when the state file could not be written; the message is stored in `persist_error()` and passed to the `PersistReporter`.

```mermaid
flowchart TD
    E["provider_api::Error only"] --> F["factory constructors<br/>alignment, internal"]
    E --> O["operations<br/>auth.expired, location, stat, upload,<br/>quota, download, list, cancelled"]
    E --> C["control methods<br/>credentials.rejected, internal"]
    E --> P["persistence failures<br/>not errors: persist_error plus reporter"]
```

## Configuration and features

The crate has no Cargo features and reads no configuration keys.

Constructor parameters:

| Parameter | Meaning |
| --- | --- |
| `clock: Arc<dyn Clock>` | Source of object and folder timestamps. |
| `piece_alignment: u64` | Reported by `capabilities`; must be non-zero. |
| `range_reads: bool` | Whether `open_download` accepts a range. |
| `initial_quota: QuotaState` | Quota copied into each new account. |
| `root: PathBuf` | Dev state and blob directory; dev constructors only. |
| `authorize_delay_ms: u64` | In-flight delay for `authorize`; dev constructors only. |
| `sleeper: Arc<dyn Sleeper>` | Sleep implementation for that delay. |
| `rng: Box<dyn Rng + Send>` | Key generation for the dev object store. |
| `persist_reporter: Arc<dyn PersistReporter>` | Sink for persistence problems. |

Crate constants:

| Item | Value |
| --- | --- |
| `STATE_FILE_NAME` | `"local-state"` |
| `AUTHORIZE_CANCEL_POLL_MS` | 1000 |
| `KEY_FILE_NAME` (private) | `"object.key"` |
| `OBJECTS_DIR` (private) | `"objects"` |
| `STAGING_DIR` (private) | `".staging"` |
| `KEY_VERSION` (private) | 1 |
| `SEGMENT_SIZE` (private) | 65 536 bytes |

Desktop configuration, in `crates/app/src/bootstrap.rs`:

| Value | Setting |
| --- | --- |
| Alignment | 262 144 |
| Quota | 10 GiB finite |
| Root | `<data dir>/local-provider` |
| State file | `<data dir>/local-provider/local-state`, a legacy `mock-state` file is renamed to it on first start |

The `dev-local-provider` Cargo feature on `daemon` and `app` enables it for development builds.

`[local] authorize_delay_ms` in `config.toml` controls the simulated sign-in delay. The default is 3000 ms and the maximum is 3 600 000 ms; an out-of-range or wrongly typed value produces a configuration warning and falls back to the default (`crates/app/src/config_file.rs:32-33,210-242`).

```mermaid
flowchart LR
    C1["clock"] --> F["build_factory"]
    C2["piece_alignment"] --> F
    C3["range_reads"] --> F
    C4["initial_quota"] --> F
    D1["root"] --> G["build_dev_factory"]
    D2["authorize_delay_ms plus sleeper"] --> G
    D3["rng"] --> G
    D4["persist_reporter"] --> G
    PC["app config: alignment 262144,<br/>quota 10 GiB, root, delay"] --> F
    PC --> G
```

Test suites use `DEFAULT_ALIGNMENT` 262 144 and `DEFAULT_TOTAL` 16 106 127 360 in `crates/provider-local/tests/common/mod.rs:19-20`.

## Testing

Run the crate's tests with:

```sh
cargo nextest run -p provider-local
```

The crate has 27 integration test files under `crates/provider-local/tests` and unit tests inside `crates/provider-local/src/object_store/tests.rs` and `crates/provider-local/src/persist/tests.rs`.

Shared helpers live in `crates/provider-local/tests/common/mod.rs`:

- `TestClock`: settable milliseconds and a fail switch;
- `TestHost`: an `AuthHost` with a cancel flag and a count of `open_url` calls;
- `StepSleeper`: a poll-driven sleeper that records each requested chunk; `ImmediateSleeper` returns at once;
- `drive_delayed`: advances the clock by the requested sleep chunk and releases the sleeper until the future resolves;
- `DevRng`: a deterministic byte sequence;
- `temp_root`: a unique temporary directory per test;
- `block_on`: one poll, with a panic if the future is not ready;
- `factory_with` and `default_factory`: configured factories.

Fixtures under `tests/fixtures`:

- `credential_layout.txt`: the nine credential bytes for account 1;
- `clock_stamps.txt`: millisecond counts and the exact formatted timestamps;
- `md5_vectors.txt`: inputs and digests for the empty object and `abc`.

Coverage highlights: `armed_faults.rs` checks arming, one-shot behavior, staged skips and refusal of impossible arms; `fail_after_n.rs` includes a proptest that a failed send stores a prefix that completes the object. `persistence.rs` and `durable_uploads.rs` rebuild the factory and resume; `encrypted_objects.rs` inspects the blobs on disk. `no_log_events.rs` installs a tracing subscriber and asserts that the crate emits no events; `quota_enforcement.rs` checks the pin and the reporting. `external_modify.rs` and `cancel_before_change.rs` check out-of-band changes and cancellation.

Tests use temporary directories and fabricated credentials. Nothing in the suite needs a network or a real account.

```mermaid
flowchart TD
    T["cargo nextest run -p provider-local"] --> I["27 integration test files"]
    T --> U["unit tests<br/>object_store, persist"]
    I --> H["tests/common helpers<br/>TestClock, TestHost, StepSleeper, DevRng"]
    I --> F["fixtures<br/>credentials, clock stamps, md5 vectors"]
    I --> C["coverage: armed faults, fail-after, persistence,<br/>encrypted objects, quota, external modify, cancel"]
```

## Gotchas

- Credentials are `[1][account: u64 big-endian]` and upload tokens are `[1][account: u64][session: u64]`. They are predictable by design and are not secrets; a test can forge either one.
- `restore` only works inside the factory that issued the credentials. A second in-memory factory rejects the same bytes with `provider.credentials.rejected`; a dev factory accepts them again because the account is in the state file.
- `authorize` always creates a new account. There is no way to re-authorize an existing one, and account numbers are never reused, including after a restart.
- `AuthHost::open_url` is never called. A host that counts opens records zero, and a wrong URL cannot be detected through this provider.
- Two clocks are in play. `authorize` uses the host clock for the delay and for one validity check; object and folder timestamps use the factory clock. A failing factory clock fails `ensure_location` and `finish` with `provider.internal` even when the host clock works.
- `ensure_location` consumes object ids. The root is created first, so the first kind folder is `m2` and the first finished file after one `ensure_location` is `m3`. Tests rely on that order.
- An older duplicate wins. Inserting a folder with an earlier creation time changes what `ensure_location` returns; the newer folder is not deleted.
- Quota is reported relative to a pin. `set_quota` records the current object sum; reported used is the pinned used value plus the change in object size, saturating at zero. Deleting after the pin can report less than the pinned value.
- A finite quota is checked twice: at `begin_upload` against the declared total, and at `send_piece` against the same total.
- `arm_fail_after_download` is consumed by the next successful `open_download`, not by the next `read_chunk`. Arming while a body is already open does not affect that body.
- A short body stays short. After a missing or shrunken object, every read on that body returns `provider.download.short`; open a new body to recover.
- Page tokens are stringified skip offsets, refused unless this account issued them. `"0"` is never issued, so it returns `provider.internal`; an empty token is treated as no token.
- Any mutable borrow of the state guard rewrites the state file, including `capabilities`, `account_info` and `stat`. The write happens in `Drop` while the mutex is still held, so other threads block on disk I/O during it (`crates/provider-local/src/state.rs:311-316` and `:318-348`).
- State-file persistence never fails a provider call. Check `persist_error()` or the reporter; a successful-looking operation can leave the state file unchanged. Blob writes are different: an object-store failure does fail the operation that triggered it.
- Structural corruption loses every account, while a missing blob loses one object and a missing staging blob loses one session. The two are reported with different messages.
- Fault arms, issued page tokens, recorded download opens, the revoked flag and the fail-after limits are not persisted. Upload sessions are persisted, with their buffers in staging blobs.
- Restore of a revoked account succeeds and returns an already-expired provider; the flag is not persisted, so after a restart the same account is usable again.
- `build_factory` reports `ProviderId::Gdrive` and the dev constructor reports `ProviderId::Local`. Tests that assert provider identity depend on which constructor was used.
- Dev blobs are encrypted with a key stored in the same directory (`object.key`, 32 bytes, `0600` on Unix). Anyone who can read the data directory can decrypt them; the key is not protected by the vault.
- The container binding id `[7; 16]` and binding number 1 are fixed, so two dev stores differ only by their keys. Copying a blob between roots makes it undecryptable.
- With a store, each `send_piece` clones the whole session buffer, rewrites the entire staging blob and re-encrypts it. Upload cost grows quadratically with the number of pieces, and the whole file is held in memory. This is acceptable only because the crate is dev-only.
- `modify_object` writes the new blob before updating metadata, so a failed write leaves the old size and checksum in place. `delete_object` and `delete_external` remove metadata first.
- `download_opens` records every successful open for the lifetime of the account and is never trimmed.
- The crate emits no tracing events by design; persistence problems go to the reporter and to `persist_error()`, not to the log by themselves.

```mermaid
flowchart LR
    A["any mutable guard borrow"] --> A1["state file rewritten, even on capabilities or stat"]
    B["persistence failure"] --> B1["call succeeds, persist_error set"]
    C["structural corruption"] --> C1["all accounts lost"]
    D["missing blob"] --> D1["one object or session lost"]
    E["restore outside the issuing factory"] --> E1["credentials rejected; dev factory accepts"]
    F["send_piece with a store"] --> F1["whole staging blob rewritten: quadratic cost"]
```

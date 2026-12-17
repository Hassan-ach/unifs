# Ports and injection

## What it is

A port is a trait that marks a boundary where the program touches something outside its own memory. Time, random bytes, local files, browser launch, credential storage, the provider network, the OAuth loopback listener and video frame decoding are all ports. A production adapter implements the trait in `app`, `daemon` or an adapter crate; a fake implements it in tests. The composition root (`daemon`) decides which implementation is used. SQLite persistence is the one boundary that is not a trait: `db::Database` is a concrete handle that `app` opens and passes to the flows.

```mermaid
flowchart LR
    CORE["core logic"] --> PORT["port trait"]
    PORT --> PROD["production adapter in app, daemon or adapter crate"]
    PORT --> FAKE["test fake"]
```

## Why the project uses it

Engine crates (`vault`, `crypto`, `storage`, `sync`, `db`, `vfs`, `media`) must stay pure, because their decisions are tested without a network, a clock or a user. The dependency rules also stop engine crates from depending on a provider implementation. A trait boundary is the only way to satisfy both rules. It also makes tests deterministic: the same code that runs against Google Drive runs against an in-memory factory with a manual clock and a fixed RNG.

```mermaid
flowchart LR
    ENGINE["engine crates"] -->|"depend on"| TRAIT["support, provider-api and storage traits"]
    TRAIT --> APPAD["adapters in app"]
    APPAD --> PROVIDER["provider implementation"]
    ENGINE -.->|"must not depend on"| PROVIDER
```

## How it works in Unifs

### The ports

| Capability | Port | Production adapter | Test fake |
| --- | --- | --- | --- |
| Wall clock for core decisions | `support::Clock` | `app::SystemClock` | `testkit::ManualClock`; `SteppedClock` behind `test-util` |
| Random bytes | `support::Rng` | `app::SystemRng` (getrandom) | `testkit::FixedSeedRng` and `FailingRng` behind `test-util` |
| Local files | `app::LocalFiles`, `ReadHandle`, `WriteHandle` | `app::SystemFiles` | `MemoryFiles` in `crates/app/tests/common/mod.rs` |
| Browser launch | `app::Browser` | `app::SystemBrowser` | `RecordingBrowser` in app tests |
| Credential storage | `credstore::CredStore` | `KeyringCredStore` on Linux and macOS | `MemoryCredStore`, including fault modes |
| Provider network | `provider_api::ProviderFactory`, `StorageProvider` | `GDriveFactory` with an injected `reqwest::Client` | `provider_local::MockFactory`; `wiremock` for HTTP-level GDrive tests |
| Consent host | `provider_api::AuthHost` | `ConnectHost` in `app`, wrapping `Browser`, `CancelFlag` and `Clock` | `TestHost` in `crates/testkit/tests/common/mod.rs` |
| OAuth callback listener | `oauth_kit::LoopbackPort` | `TokioLoopbackPort` from `default_loopback_port` | `ScriptedPort` in oauth-kit tests |
| Video frame decode | `app::VideoFrameDecoder` | none wired in `daemon` | `FakeDecoder` in app unit tests |

`storage` re-exports `support::Clock` and `support::Rng`, so engines can name both without a second definition. The storage crate also takes non-time ports as arguments: `Providers` maps an `AccountId` to a `&dyn StorageProvider`, `CommitSink` receives committed changes, `JournalStore` and `ReservationStore` persist operation state, and `RetryControl` is called before a retry.

```mermaid
flowchart LR
    subgraph TIME["time and entropy"]
        CLOCK[Clock]
        RNG[Rng]
    end
    subgraph LOCALIO["local I/O"]
        FILES[LocalFiles]
        BROWSER[Browser]
        CREDS[CredStore]
    end
    subgraph NET["network"]
        FACTORY[ProviderFactory]
        PROVIDER[StorageProvider]
        AUTH[AuthHost]
        LOOP[LoopbackPort]
    end
    subgraph MEDIA["media"]
        DECODER[VideoFrameDecoder]
    end
```

### Startup wiring

`daemon` selects the provider and the persistence paths, lets the builder fill every other port with its system adapter, and serves the resulting handle over IPC.

```mermaid
flowchart LR
    D["daemon::main"] -->|AppConfig, paths, factory| B["UnifsAppBuilder"]
    B --> C["CoreState: clock, rng, files, browser, credstore, decoder"]
    D -->|IPC| U["ui-cli / ui-nsh"]
    C --> E["engine calls with plain values or port references"]
    C --> P["ProviderFactory: Google Drive or local"]
```

1. `daemon::main` reads `--data-dir` / `UNIFS_DATA_DIR` (else `app::data_dir()`), creates the data directory, and calls `bootstrap_daemon`. Google Drive is used when `[gdrive]` is complete; the local factory is installed when the `dev-local-provider` feature is enabled.
2. The bootstrap calls `UnifsAppBuilder` setters for config, database path, cache directory, and the factory. Tests call the same setters for clock, RNG, files, browser, credential store and video decoder.
3. `UnifsAppBuilder::build` fills each port that was not supplied with its system adapter. An injected value always wins. A zero bus capacity is rejected before any adapter is built.
4. `build` constructs `CoreState`, which holds the ports for the whole application lifetime.
5. `ipc::Server` serves `CoreHandle` on the Unix socket. Clients do not receive app ports.
6. A connect command wraps the core browser, the request's `CancelFlag` and the core clock in `ConnectHost`, which implements `AuthHost` for the provider factory.
7. Command flows borrow the ports from `CoreState`. They pass plain values into engine functions and pass `&mut dyn Rng` only where randomness is required.

### Clients

`ui-cli` and `ui-nsh` connect over IPC. They submit `Command` values and poll request events. The CLI prints progress and results; the desktop client renders screens from the same protocol. Integration tests may stand up an in-process daemon instead of a socket.

```mermaid
flowchart LR
    CLI[ui-cli] --> IPC[IPC CoreHandle]
    NSH[ui-nsh] --> IPC
    IPC --> DAEMON[daemon app]
    TESTS["integration tests"] --> INPROC["in-process daemon"]
```

### Retry and cancellation

Retry policy is a value: `RetryPolicy::from(&AppConfig)` copies three configuration keys. `retry_decision` maps an error kind and attempt to `Retry`, `Wait`, `Fail` or `UserActionRequired` without I/O. `jittered_delay` takes the RNG explicitly, so a caller can test the policy without entropy and can report an entropy failure where it occurs.

Cancellation is one shared `CancelFlag`, an atomic boolean. Providers receive it in `list_page`, `send_piece` and `read_chunk`. The app exposes the same flag through `AuthHost::cancel_flag`. `CancelRetry::before_retry` checks it before another attempt and returns a cancelled error instead of continuing.

```mermaid
flowchart LR
    P["RetryPolicy from AppConfig"] --> RD["retry_decision: Retry, Wait, Fail, UserActionRequired"]
    RD --> JD["jittered_delay with Rng"]
    CF["CancelFlag"] --> PROV["list_page, send_piece, read_chunk"]
    CF --> AH["AuthHost::cancel_flag"]
    CF --> CR["CancelRetry::before_retry"]
```

### Frame decoding

Video thumbnails are the only media path with a port. `app::files::upload_files` probes the file, and when the probe reports a video and a decoder is present, it calls `VideoFrameDecoder::decode_frame`, wraps the RGB bytes in `media::RgbFrame`, and renders the thumbnail through the media crate. Image thumbnails do not need a decoder and are rendered in-process. A missing decoder is not an error; the upload continues without a video thumbnail.

```mermaid
flowchart LR
    F["uploaded video"] --> PROBE["probe"]
    PROBE --> DEC{"decoder present?"}
    DEC -- yes --> DF["decode_frame"]
    DF --> RGB["media::RgbFrame"]
    RGB --> THUMB["thumbnail"]
    DEC -- no --> SKIP["upload continues without a video thumbnail"]
    IMG["image"] --> THUMB
```

## Where it lives in the code

| Area | Path | Related page |
| --- | --- | --- |
| Clock and RNG traits, retry decisions | `crates/support/src/clock.rs`, `rng.rs`, `retry.rs` | [support](../crates/support.md) |
| Feature-gated deterministic clock and RNG | `crates/support/src/test_util.rs` | [support](../crates/support.md) |
| App-side ports and system adapters | `crates/app/src/ports.rs` | [app](../crates/app.md) |
| Builder and default wiring | `crates/app/src/builder/mod.rs` | [app](../crates/app.md) |
| Auth host adapter | `crates/app/src/accounts/mod.rs` | [app](../crates/app.md) |
| Journal, reservation and commit adapters | `crates/app/src/storage_adapters/` | [app](../crates/app.md) |
| Composition root | `crates/daemon/src/main.rs` | [Architecture](../architecture.md) |
| Provider traits and cancellation | `crates/provider-api/src/traits.rs` | [provider-api](../crates/provider-api.md) |
| OAuth browser and loopback ports | `crates/oauth-kit/src/launcher.rs`, `port.rs`, `default_port.rs` | [oauth-kit](../crates/oauth-kit.md) |
| Credential store trait | `crates/credstore/src/store.rs` | [credstore](../crates/credstore.md) |
| Google Drive factory | `crates/provider-gdrive/src/factory.rs` | [provider-gdrive](../crates/provider-gdrive.md) |
| Manual clock and fixed RNG | `crates/testkit/src/clock.rs`, `rng.rs` | [testkit](../crates/testkit.md) |
| Local provider fake and fault controls | `crates/provider-local/src/factory/` | [provider-local](../crates/provider-local.md) |

Key rustdoc entries: [support::Clock](../api/support/trait.Clock.html), [support::Rng](../api/support/trait.Rng.html), [retry_decision](../api/support/fn.retry_decision.html), [LocalFiles](../api/app/trait.LocalFiles.html), [Browser](../api/app/trait.Browser.html), [VideoFrameDecoder](../api/app/trait.VideoFrameDecoder.html), [UnifsAppBuilder](../api/app/struct.UnifsAppBuilder.html), [AuthHost](../api/provider_api/trait.AuthHost.html), [CancelFlag](../api/provider_api/struct.CancelFlag.html), [ProviderFactory](../api/provider_api/trait.ProviderFactory.html), [StorageProvider](../api/provider_api/trait.StorageProvider.html), [CommitSink](../api/storage/trait.CommitSink.html), [JournalStore](../api/storage/trait.JournalStore.html), [GDriveFactory](../api/provider_gdrive/struct.GDriveFactory.html), [ManualClock](../api/testkit/struct.ManualClock.html), [CredStore](../api/credstore/trait.CredStore.html), [LoopbackPort](../api/oauth_kit/trait.LoopbackPort.html).

```mermaid
flowchart TB
    subgraph SUPPORT["support"]
        CLOCK["clock.rs, rng.rs, retry.rs"]
        TESTUTIL["test_util.rs behind test-util"]
    end
    subgraph APP["app"]
        PORTS["ports.rs: LocalFiles, Browser, VideoFrameDecoder"]
        BUILDER["builder: default wiring"]
        AUTH["accounts: AuthHost"]
        ADAPT["storage_adapters: journal, reservation, commit"]
    end
    subgraph EXTERNAL["external crates"]
        PROV["provider-api: traits and CancelFlag"]
        OAUTH["oauth-kit: launcher, loopback"]
        CRED["credstore: store"]
        GDRIVE["provider-gdrive: factory"]
    end
    DAEMON["daemon: composition root"]
    TESTKIT["testkit and provider-local fakes"]
    DAEMON --> BUILDER
    BUILDER --> PORTS
    BUILDER --> CLOCK
    BUILDER --> GDRIVE
    BUILDER --> CRED
    AUTH --> PROV
    OAUTH --> AUTH
    PORTS --> ADAPT
    TESTKIT --> BUILDER
    TESTUTIL --> CLOCK
```

## Rules and invariants

- Outside the adapters and the composition root, production code reaches the operating system only through the listed ports. Persistence is the exception: `db::Database` owns a SQLite connection.
- `support::Clock` and `support::Rng` are the only core definitions of time and randomness. `storage` re-exports them rather than defining new traits.
- An injected service port wins over the builder default, and the builder fills a field only when it is `None`. The internally built `GDriveFactory` is the exception described below.
- The clock is one shared instance for the application lifetime. Command flows share one cloneable `AppRng`; a `GDriveFactory` built by the builder receives a separate `SystemRng`.
- Decision functions are pure. `retry_decision`, `backoff_bound` and the placement, sync and vault planners take inputs by value and return values. Randomness is a parameter, never a hidden call.
- Cancellation is one `CancelFlag` shared by the UI request, the auth host and the provider calls.
- Secrets cross ports as `SecretBytes` or `SecretString`; they are not logged and are not placed on the global event broadcast.
- A zero command, query or event capacity is an error (`app.config.bus`), not a silent default.
- Clients cannot construct an app port and cannot reach the core except through IPC `CoreHandle`.

```mermaid
flowchart TD
    R["port rule"] --> OS["production code reaches the OS only through ports"]
    OS --> EXC["exception: db::Database owns SQLite"]
    R --> INJECT["injected port wins, the builder fills only None"]
    R --> PURE["decision functions take values, randomness is a parameter"]
    R --> SHARED["one shared clock, one CancelFlag"]
    R --> SECRET["secrets cross as SecretBytes or SecretString"]
    R --> CLIENT["clients cannot construct a port, only IPC"]
```

## Limitations and trade-offs

- The production binary does not inject a `VideoFrameDecoder`. `UnifsAppBuilder` defaults it to `None` and `daemon` never calls `with_video_decoder`, so video uploads get no thumbnail until a decoder is wired.
- Network access is expressed as provider calls, not as a separate HTTP port. `GDriveFactory` holds the concrete `reqwest::Client`; tests either replace the whole factory or intercept HTTP with `wiremock`.
- `oauth_kit::default_loopback_port` requires a current multi-thread tokio runtime and fails with `listener_runtime_unavailable` otherwise. This constrains how the OAuth flow can be embedded.
- `app::Browser` reports only success or failure. It cannot wait for the user to finish consent; the loopback listener does that.
- `LocalFiles` models whole-file and stream access, size, rename and remove. It has no permissions, ownership, fsync or atomic-replace operation. `SystemFiles::remove` treats a missing file as success.
- `AppRng` serializes every random draw behind a mutex. This keeps one RNG instance across threads and gives up parallel entropy drawing.
- The OS keyring store exists only on Linux and macOS with the `os-keyring` feature. Without it, the only credential store is `MemoryCredStore`, so stored credentials do not survive a restart. Windows builds are rejected by `compile_error!` in `crates/support/src/lib.rs`.
- The app's `RetryControl` implementation (`CancelRetry` in `crates/app/src/storage_adapters/mod.rs`) checks cancellation and ignores the delay argument. Retry loops call `plan_retry` and continue immediately, so the computed backoff does not pace retries in the core today.
- `.with_rng(...)` feeds the app's `AppRng` but not a `GDriveFactory` that the builder constructs itself. That factory is created with `Box::new(SystemRng)`, so the injected RNG does not reach provider flow material on that path. Tests that need control there inject the whole factory.
- Adapters and the composition root are the deliberate exceptions to the no-direct-I/O rule: `crates/app/src/config_file.rs` reads the config file with `std::fs`, `bootstrap_daemon` creates the data directory before the app exists, and the local provider persists its state with direct filesystem I/O.

```mermaid
flowchart LR
    P["ports"] --> L1["no VideoFrameDecoder wired in daemon"]
    P --> L2["network is provider calls, no separate HTTP port"]
    P --> L3["loopback needs a multi-thread tokio runtime"]
    P --> L4["Browser reports only success or failure"]
    P --> L5["LocalFiles has no permissions, fsync or atomic replace"]
    P --> L6["AppRng serializes draws behind a mutex"]
    P --> L7["keyring only on Linux and macOS with os-keyring"]
    P --> L8["CancelRetry ignores the delay, backoff does not pace retries"]
    P --> L9["with_rng does not reach the builder-made GDriveFactory"]
```

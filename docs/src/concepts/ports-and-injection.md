# Ports and injection

## What it is

A port is a trait that marks a boundary where the program touches something outside its own memory. Time, random bytes, local files, browser launch, credential storage, the provider network, the OAuth loopback listener, file dialogs, request identifiers and video frame decoding are all ports. A production adapter implements the trait in `app`, `desktop` or an adapter crate; a fake implements it in tests. The composition root decides which implementation is used. SQLite persistence is the one boundary that is not a trait: `db::Database` is a concrete handle that `app` opens and passes to the flows.

## Why the project uses it

Engine crates (`vault`, `crypto`, `storage`, `sync`, `db`, `vfs`, `media`) must stay pure, because their decisions are tested without a network, a clock or a user. The dependency rules also stop engine crates from depending on a provider implementation and stop `ui-gpui` from depending on `app`. A trait boundary is the only way to satisfy both rules. It also makes tests deterministic: the same code that runs against Google Drive runs against an in-memory factory with a manual clock and a fixed RNG.

## How it works in Unifs

### The ports

| Capability | Port | Production adapter | Test fake |
| --- | --- | --- | --- |
| Wall clock for core decisions | `support::Clock` | `app::SystemClock` | `testkit::ManualClock`; `SteppedClock` behind `test-util` |
| Random bytes | `support::Rng` | `app::SystemRng` (getrandom) | `testkit::FixedSeedRng` and `FailingRng` behind `test-util` |
| Local files | `app::LocalFiles`, `ReadHandle`, `WriteHandle` | `app::SystemFiles` | `MemoryFiles` in `crates/app/tests/common/mod.rs` |
| Browser launch | `app::Browser` | `app::SystemBrowser` | `RecordingBrowser` in app tests |
| Credential storage | `credstore::CredStore` | `KeyringCredStore` on Linux, macOS and Windows; `MemoryCredStore` elsewhere | `MemoryCredStore`, including fault modes |
| Provider network | `provider_api::ProviderFactory`, `StorageProvider` | `GDriveFactory` with an injected `reqwest::Client` | `provider_local::MockFactory`; `wiremock` for HTTP-level GDrive tests |
| Consent host | `provider_api::AuthHost` | `ConnectHost` in `app`, wrapping `Browser`, `CancelFlag` and `Clock` | `TestHost` in `crates/testkit/tests/common/mod.rs` |
| OAuth callback listener | `oauth_kit::LoopbackPort` | `TokioLoopbackPort` from `default_loopback_port` | `ScriptedPort` in oauth-kit tests |
| Request identifiers (UI) | `ui_gpui::IdentifierSource` | `DesktopIdentifiers` (UUID v4) | `FakeIdentifiers` |
| File dialogs (UI) | `ui_gpui::FileDialogs` | `DesktopDialogs` (gpui-kit prompts) | `FakeDialogs` |
| Selected file size (UI) | `ui_gpui::FileMetadata` | `DesktopMetadata` (`std::fs::metadata`) | `FakeMetadata` |
| Display clock (UI) | `ui_gpui::ports::Clock` | `DesktopClock` | `FakeClock` |
| Video frame decode | `app::VideoFrameDecoder` | none wired in `desktop` | `FakeDecoder` in app unit tests |

`storage` re-exports `support::Clock` and `support::Rng`, so engines can name both without a second definition. The storage crate also takes non-time ports as arguments: `Providers` maps an `AccountId` to a `&dyn StorageProvider`, `CommitSink` receives committed changes, `JournalStore` and `ReservationStore` persist operation state, and `RetryControl` is called before a retry.

### Startup wiring

`desktop` supplies every production port and passes the resulting handle to the UI.

```mermaid
flowchart LR
    D["desktop::main"] -->|AppConfig, paths, factory| B["UnifsAppBuilder"]
    B --> C["CoreState: clock, rng, files, browser, credstore, decoder"]
    D -->|UiPorts| U["ui-gpui"]
    C --> E["engine calls with plain values or port references"]
    C --> P["ProviderFactory: Google Drive or dev local"]
    U --> G["gpui-kit prompts, UUID, system time"]
```

1. `desktop::main` reads `config.toml`, creates the data directory, and selects a provider: `GDriveFactory` when `[gdrive]` is complete, or the dev local factory when the `dev-local-provider` feature is enabled.
2. It calls `UnifsAppBuilder` setters for the values it owns: config, database path, cache directory, and the factory. Tests call the same setters for clock, RNG, files, browser, credential store and video decoder.
3. `UnifsAppBuilder::build` fills each port that was not supplied with its system adapter. An injected value always wins. A zero bus capacity is rejected before any adapter is built.
4. `build` constructs `CoreState`, which holds the ports for the whole application lifetime.
5. `desktop` builds `UiPorts` separately and passes it with the `CoreHandle` to `ui_gpui::run_with_outcome`. The UI has no default implementations; `desktop` supplies the required ports, and environment and metadata are optional additions.
6. A connect command wraps the core browser, the request's `CancelFlag` and the core clock in `ConnectHost`, which implements `AuthHost` for the provider factory.
7. Command flows borrow the ports from `CoreState`. They pass plain values into engine functions and pass `&mut dyn Rng` only where randomness is required.

### Multiple composition roots

`desktop` is not the only composition root. `crates/ui-cli/src/main.rs` also builds `UnifsApp` through `UnifsAppBuilder`, obtains `CoreHandle`, and submits `Command` values through the same bus protocol. It uses the same ports (clock, RNG, files, browser, credential store) and the same profile selection (`Cloud` or `LocalDevelopment` via the `local-provider` feature). The two UIs differ only in how they render progress and results: `ui-gpui` renders in a GPUI window, while `ui-cli` polls the per-request event stream and prints to stdout/stderr.

### Retry and cancellation

Retry policy is a value: `RetryPolicy::from(&AppConfig)` copies three configuration keys. `retry_decision` maps an error kind and attempt to `Retry`, `Wait`, `Fail` or `UserActionRequired` without I/O. `jittered_delay` takes the RNG explicitly, so a caller can test the policy without entropy and can report an entropy failure where it occurs.

Cancellation is one shared `CancelFlag`, an atomic boolean. Providers receive it in `list_page`, `send_piece` and `read_chunk`. The app exposes the same flag through `AuthHost::cancel_flag`. `CancelRetry::before_retry` checks it before another attempt and returns a cancelled error instead of continuing.

### Frame decoding

Video thumbnails are the only media path with a port. `app::files::upload_files` probes the file, and when the probe reports a video and a decoder is present, it calls `VideoFrameDecoder::decode_frame`, wraps the RGB bytes in `media::RgbFrame`, and renders the thumbnail through the media crate. Image thumbnails do not need a decoder and are rendered in-process. A missing decoder is not an error; the upload continues without a video thumbnail.

## Where it lives in the code

| Area | Path | Related page |
| --- | --- | --- |
| Clock and RNG traits, retry decisions | `crates/support/src/clock.rs`, `rng.rs`, `retry.rs` | [support](../crates/support.md) |
| Feature-gated deterministic clock and RNG | `crates/support/src/test_util.rs` | [support](../crates/support.md) |
| App-side ports and system adapters | `crates/app/src/ports.rs` | [app](../crates/app.md) |
| Builder and default wiring | `crates/app/src/builder/mod.rs` | [app](../crates/app.md) |
| Auth host adapter | `crates/app/src/accounts/mod.rs` | [app](../crates/app.md) |
| Journal, reservation and commit adapters | `crates/app/src/storage_adapters/` | [app](../crates/app.md) |
| UI ports | `crates/ui-gpui/src/ports.rs`; fakes in `crates/ui-gpui/src/testing.rs` | [ui-gpui](../crates/ui-gpui.md) |
| Composition root and desktop adapters | `crates/desktop/src/main.rs`, `ports.rs`, `dev_local.rs`, `profile.rs` | [desktop](../crates/desktop.md) |
| Provider traits and cancellation | `crates/provider-api/src/traits.rs` | [provider-api](../crates/provider-api.md) |
| OAuth browser and loopback ports | `crates/oauth-kit/src/launcher.rs`, `port.rs`, `default_port.rs` | [oauth-kit](../crates/oauth-kit.md) |
| Credential store trait | `crates/credstore/src/store.rs` | [credstore](../crates/credstore.md) |
| Google Drive factory | `crates/provider-gdrive/src/factory.rs` | [provider-gdrive](../crates/provider-gdrive.md) |
| Manual clock and fixed RNG | `crates/testkit/src/clock.rs`, `rng.rs` | [testkit](../crates/testkit.md) |
| Local provider fake and fault controls | `crates/provider-local/src/factory/` | [provider-local](../crates/provider-local.md) |

Key rustdoc entries: [support::Clock](../api/support/trait.Clock.html), [support::Rng](../api/support/trait.Rng.html), [retry_decision](../api/support/fn.retry_decision.html), [LocalFiles](../api/app/trait.LocalFiles.html), [Browser](../api/app/trait.Browser.html), [VideoFrameDecoder](../api/app/trait.VideoFrameDecoder.html), [UnifsAppBuilder](../api/app/struct.UnifsAppBuilder.html), [UiPorts](../api/ui_gpui/ports/struct.UiPorts.html), [FileDialogs](../api/ui_gpui/ports/trait.FileDialogs.html), [IdentifierSource](../api/ui_gpui/ports/trait.IdentifierSource.html), [FileMetadata](../api/ui_gpui/ports/trait.FileMetadata.html), [AuthHost](../api/provider_api/trait.AuthHost.html), [CancelFlag](../api/provider_api/struct.CancelFlag.html), [ProviderFactory](../api/provider_api/trait.ProviderFactory.html), [StorageProvider](../api/provider_api/trait.StorageProvider.html), [CommitSink](../api/storage/trait.CommitSink.html), [JournalStore](../api/storage/trait.JournalStore.html), [GDriveFactory](../api/provider_gdrive/struct.GDriveFactory.html), [ManualClock](../api/testkit/struct.ManualClock.html), [CredStore](../api/credstore/trait.CredStore.html), [LoopbackPort](../api/oauth_kit/trait.LoopbackPort.html), [DesktopClock](../api/unifs_desktop/ports/struct.DesktopClock.html).

## Rules and invariants

- Outside the adapters and the composition root, production code reaches the operating system only through the listed ports. Persistence is the exception: `db::Database` owns a SQLite connection.
- `support::Clock` and `support::Rng` are the only core definitions of time and randomness. `storage` re-exports them rather than defining new traits.
- An injected service port wins over the builder default, and the builder fills a field only when it is `None`. The internally built `GDriveFactory` is the exception described below.
- The clock is one shared instance for the application lifetime. Command flows share one cloneable `AppRng`; a `GDriveFactory` built by the builder receives a separate `SystemRng`.
- Decision functions are pure. `retry_decision`, `backoff_bound` and the placement, sync and vault planners take inputs by value and return values. Randomness is a parameter, never a hidden call.
- Cancellation is one `CancelFlag` shared by the UI request, the auth host and the provider calls.
- Secrets cross ports as `SecretBytes` or `SecretString`; they are not logged and are not placed on the global event broadcast.
- A zero command, query or event capacity is an error (`app.config.bus`), not a silent default.
- The UI owns only its ports. It cannot construct an app port and cannot reach the core except through `CoreHandle`.

## Limitations and trade-offs

- Two `Clock` traits exist. `support::Clock` is used for core decisions and validates timestamps; `ui_gpui::ports::Clock` is used for display and returns `ui_gpui::Error`. `DesktopClock` builds a `Timestamp` directly without the `support` validation.
- The production binary does not inject a `VideoFrameDecoder`. `UnifsAppBuilder` defaults it to `None` and `desktop` never calls `with_video_decoder`, so video uploads get no thumbnail until a decoder is wired.
- Network access is expressed as provider calls, not as a separate HTTP port. `GDriveFactory` holds the concrete `reqwest::Client`; tests either replace the whole factory or intercept HTTP with `wiremock`.
- `oauth_kit::default_loopback_port` requires a current multi-thread tokio runtime and fails with `listener_runtime_unavailable` otherwise. This constrains how the OAuth flow can be embedded.
- `app::Browser` reports only success or failure. It cannot wait for the user to finish consent; the loopback listener does that.
- `LocalFiles` models whole-file and stream access, size, rename and remove. It has no permissions, ownership, fsync or atomic-replace operation. `SystemFiles::remove` treats a missing file as success.
- `AppRng` serializes every random draw behind a mutex. This keeps one RNG instance across threads and gives up parallel entropy drawing.
- Outside Linux, macOS and Windows the default credential store is in memory, so stored credentials do not survive a restart.
- The app's `RetryControl` implementation ignores the delay argument (`crates/app/src/storage_adapters/mod.rs:51-56`). Retry loops call `plan_retry` and continue immediately, so the computed backoff does not pace retries in the core today.
- `.with_rng(...)` feeds the app's `AppRng` but not a `GDriveFactory` that the builder constructs itself. That factory is created with `Box::new(SystemRng)` (`crates/app/src/builder/mod.rs:185-190`), so the injected RNG does not reach provider flow material on that path. Tests that need control there inject the whole factory.
- Adapters and the composition root are the deliberate exceptions to the no-direct-I/O rule: `crates/app/src/config_file.rs` reads the config file with `std::fs`, `desktop` creates the data directory before the app exists, and the dev-only local provider persists its state with direct filesystem I/O.

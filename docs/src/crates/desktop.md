# desktop

## Purpose

`desktop` is the binary and the composition root. It selects a runtime profile, reads the configuration, prepares the data directory, builds `UnifsApp`, constructs the UI ports against real operating-system services, and runs `ui_gpui::run_with_outcome` with the core handle.

It holds no domain logic. It does not execute commands, answer queries, render the interface, or encode persisted data; every decision belongs to `app` or `ui-gpui`. See [UI and core message bus](../concepts/ui-bus.md) and [Ports and injection](../concepts/ports-and-injection.md).

`ui-cli` is a second composition root that consumes `app` through the same bus protocol; see [ui-cli](ui-cli.md).

The package is named `desktop`, the binary is `unifs-desktop` (`crates/desktop/Cargo.toml:12-14`), and the rustdoc directory is `unifs_desktop`.

## Position in the workspace

`desktop` depends on:

- [`app`](app.md), which supplies `UnifsAppBuilder`, `UnifsApp`, `load_config_from` and `AppError`.
- [`ui-gpui`](ui-gpui.md), which supplies the window, the workspace view, the port traits, `EnvironmentInfo` and `run_with_outcome`.
- [`types`](types.md) for `ProviderId`, `RequestId` and `Timestamp`.
- `gpui-kit = "=0.11.0"` for the application runtime, the window, the asset bundle and the file pickers, plus `tracing`, `tracing-subscriber` and `uuid`.

[`provider-api`](provider-api.md) and [`provider-local`](provider-local.md) are optional dependencies enabled by the `dev-local-provider` feature. [`credstore`](credstore.md), `provider-api`, `provider-local` and [`protocol`](protocol.md) are dev-dependencies, used only by the tests in `crates/desktop/src` (`crates/desktop/Cargo.toml:30-34`).

Nothing depends on `desktop`; it is a workspace root. It is the only crate that depends on both `app` and `ui-gpui`, which is what makes it the place where the two sides of the bus meet. `scripts/check-dependency-rules.sh` skips `desktop` in rule 1 (UI isolation) and pins `ui-gpui` to `protocol` and `types` in rule 2, so this is the single sanctioned crossing.

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    app --> desktop
    provider_api -.-> desktop
    provider_local -.-> desktop
    types --> desktop
    ui_gpui --> desktop
    app["app"]
    desktop["desktop"]
    provider_api["provider-api"]
    provider_local["provider-local"]
    types["types"]
    ui_gpui["ui-gpui"]
```

## Main types and traits

| Name | Rustdoc link | Role |
| --- | --- | --- |
| `main` | [fn.main.html](../api/unifs_desktop/fn.main.html) | Entry point: builds the core and the ports, runs the UI, sets the exit status. |
| `DataPaths` | [struct.DataPaths.html](../api/unifs_desktop/struct.DataPaths.html) | Database and cache paths inside the data directory. |
| `StartupFailure` | [struct.StartupFailure.html](../api/unifs_desktop/struct.StartupFailure.html) | Rendered detail text for a failure that happens before the UI starts. |
| `startup_failure` | [fn.startup_failure.html](../api/unifs_desktop/fn.startup_failure.html) | Converts an `app::AppError` into a `StartupFailure` through the UI catalog. |
| `prepare_data_dir` | [fn.prepare_data_dir.html](../api/unifs_desktop/fn.prepare_data_dir.html) | Creates the data directory and returns `unifs.sqlite` and `cache` inside it. |
| `show_startup_failure` | [fn.show_startup_failure.html](../api/unifs_desktop/fn.show_startup_failure.html) | Opens a window with `FatalSurface` and exits with status 1. |
| `exit_code` | [fn.exit_code.html](../api/unifs_desktop/fn.exit_code.html) | Maps `StartupOutcome::Started` to 0 and `Fatal` to 1. |
| `window_options` | [fn.window_options.html](../api/unifs_desktop/fn.window_options.html) | The main window bounds, 700 by 360. |
| `init_logging` | [fn.init_logging.html](../api/unifs_desktop/fn.init_logging.html) | Installs one stderr `tracing` subscriber. |
| `UI_PROVIDER` | [constant.UI_PROVIDER.html](../api/unifs_desktop/constant.UI_PROVIDER.html) | The provider the UI offers when it asks the core to connect an account. |
| `DesktopIdentifiers` | [ports/struct.DesktopIdentifiers.html](../api/unifs_desktop/ports/struct.DesktopIdentifiers.html) | `IdentifierSource` that returns a fresh version-4 UUID per request. |
| `DesktopDialogs` | [ports/struct.DesktopDialogs.html](../api/unifs_desktop/ports/struct.DesktopDialogs.html) | `FileDialogs` backed by the GPUI file pickers. |
| `DesktopMetadata` | [ports/struct.DesktopMetadata.html](../api/unifs_desktop/ports/struct.DesktopMetadata.html) | `FileMetadata` that reads a file size from the filesystem. |
| `DesktopClock` | [ports/struct.DesktopClock.html](../api/unifs_desktop/ports/struct.DesktopClock.html) | `Clock` that reads `SystemTime`. |
| `RuntimeProfile` | [profile/enum.RuntimeProfile.html](../api/unifs_desktop/profile/enum.RuntimeProfile.html) | Compile-time choice between the cloud and local-development paths. |
| `data_dir_from_root`, `config_dir_from_root` | [profile/fn.data_dir_from_root.html](../api/unifs_desktop/profile/fn.data_dir_from_root.html), [profile/fn.config_dir_from_root.html](../api/unifs_desktop/profile/fn.config_dir_from_root.html) | Join a platform root with the profile directory name. |

## How it works

This shows the startup sequence from the runtime profile and configuration to the exit code, including the two builder branches.

```mermaid
flowchart TD
    main["main"]
    profile["RuntimeProfile"]
    config["app::load_config_from"]
    paths["prepare_data_dir"]
    builder["UnifsAppBuilder"]
    dev["dev_local::install"]
    gdrive["with_gdrive"]
    app["UnifsApp"]
    ports["UiPorts"]
    run["ui_gpui::run_with_outcome"]
    outcome["StartupOutcome"]
    code["exit_code"]

    main --> profile --> config --> paths --> builder
    builder -->|"dev-local-provider: install"| dev
    builder -->|"cloud: with_gdrive"| gdrive
    builder -->|build| app
    app --> ports --> run --> outcome --> code
```

### Normal startup

1. `init_logging` reads `RUST_LOG` and falls back to `warn`, writes to stderr with ANSI disabled, and ignores a second initialisation (`crates/desktop/src/main.rs:66-73`).
2. `RuntimeProfile::current()` picks `Cloud` or `LocalDevelopment` from the compiled feature and resolves the config path and the data directory for that profile.
3. `app::load_config_from(&profile.config_path())` returns a `LoadedConfig`. Each `ConfigWarning` is logged with its path, code and key; loading continues with defaults for the rejected values (`crates/desktop/src/main.rs:93-101`).
4. `prepare_data_dir` creates the data directory and returns `<data>/unifs.sqlite` and `<data>/cache` (`crates/desktop/src/main.rs:41-49`). A failure goes to `show_startup_failure`.
5. `UnifsAppBuilder::new()` receives the parsed `AppConfig`. Without the dev feature, `loaded.gdrive` is passed to `with_gdrive`; a missing `[gdrive]` section only logs a warning, and the app still builds (`crates/desktop/src/main.rs:122-130`).
6. `EnvironmentInfo` is built from the profile paths and `gdrive_configured`. The builder then receives the database path and the cache directory, and `build()` returns `UnifsApp` or an `AppError` that becomes a startup failure.
7. `UiPorts::new` receives `DesktopIdentifiers`, `DesktopDialogs`, `DesktopClock` and `UI_PROVIDER`, then `.with_environment(...)` and `.with_metadata(DesktopMetadata)` (`crates/desktop/src/main.rs:142-149`).
8. A shared `Mutex<StartupOutcome>` and a sink closure record what `run_with_outcome` reports. The sink runs before the event loop returns, so `main` can read it afterwards.
9. `ui_gpui::run_with_outcome(app.handle(), ports, sink)` installs fonts, applies the theme, opens the workspace window and runs the loop.
10. After the loop returns, `exit_code` maps the recorded outcome. A non-zero code calls `std::process::exit`. Dropping `app` at the end of `main` shuts the runtime and its tasks down through `UnifsApp::drop`.

### Startup failure path

`show_startup_failure` logs the detail, starts a GPUI application itself, calls `gpui_kit::init`, opens a window whose root is `ui_gpui::FatalSurface`, and exits with status 1 (`crates/desktop/src/main.rs:75-88`). The detail comes from `fatal::detail_for(code, kind)`: one catalog sentence plus `Error code: <code>`. Paths and provider text stay out of the window.

If the fatal window cannot be created either, the error is logged and the process still exits with 1.

### Development local provider path

With `dev-local-provider`, `dev_local::install` replaces the Google Drive wiring (`crates/desktop/src/dev_local.rs:49-76`):

1. `provider_root` returns `<data>/local-provider` and renames `<data>/mock-provider` to it once, when only the legacy directory exists.
2. `build_dev_factory_with_reporter` builds a `MockFactory` from the injected clock and RNG: `SystemClock`, alignment 262 144 bytes, range reads on, a 10 GiB finite quota, the configured `local.authorize_delay_ms`, an `AppSleeper` that sleeps through `app::sleep_ms`, and a `TracingReporter` that logs persistence problems as warnings.
3. The builder receives `with_local_database(true)` and the factory. The shared `Arc<MockFactory>` is returned so `main` can log the account count.

`main` logs a warning that the dev local provider is active and that the build is not for release (`crates/desktop/src/main.rs:115-119`).

### Ports

| Port | Behaviour |
| --- | --- |
| `IdentifierSource` | Increments an `AtomicU64` and returns `RequestId::from_uuid(Uuid::new_v4())` (`crates/desktop/src/ports.rs:26-31`). |
| `FileDialogs` | Calls `cx.prompt_for_paths` for multiple files and `cx.prompt_for_new_path` starting at the process working directory, with the suggested name as the default (`crates/desktop/src/ports.rs:35-61`). A cancelled picker yields `Ok(None)`; a picker error yields `ui_gpui::Error::DialogsFailed`. |
| `FileMetadata` | Returns `std::fs::metadata(path).len()` and `None` when the file cannot be read (`crates/desktop/src/ports.rs:65-69`). |
| `Clock` | Converts `SystemTime::now()` since the Unix epoch to milliseconds; a pre-epoch time or a value that does not fit `i64` is `Error::ClockFailed` (`crates/desktop/src/ports.rs:73-80`). |

### Profiles

`RuntimeProfile` also decides the directory names. On Linux and any other target that is neither Windows nor macOS, the cloud profile uses `unifs` and the development profile uses `unifs-dev`; on Windows and macOS they are `Unifs` and `UnifsDev` (`crates/desktop/src/profile.rs:99-117`). Data roots are `XDG_DATA_HOME` or `~/.local/share` on Linux, `LOCALAPPDATA` then `APPDATA` on Windows, and `~/Library/Application Support` on macOS. Config roots are `XDG_CONFIG_HOME` or `~/.config`, `APPDATA`, and the same Application Support directory.

When a root is missing, the data directory falls back to a profile-named directory under the temporary directory, while the config directory falls back to a relative directory name (`crates/desktop/src/profile.rs:47-59`).

## Key design decisions

- **The binary does only wiring.** Configuration parsing, database opening, provider construction and command handling all live in `app`. Keeping `main` free of decisions is what allows the app to be built the same way from tests.
- **The profile is chosen by the compiled feature, not by an environment variable.** A build with `dev-local-provider` cannot accidentally open the real vault and config directory; the two profiles have separate paths and the tests assert they differ (`crates/desktop/src/profile/tests.rs:34-50`).
- **The dev feature is refused in release builds.** `compile_error!` fires when `dev-local-provider` is enabled without `debug_assertions` (`crates/desktop/src/main.rs:3-4`), so a release artifact cannot ship the mock provider.
- **Startup failures are shown in a window.** The process exits 1 either way, but the user sees the catalog sentence and the code instead of an invisible crash on a desktop launch.
- **The process exit status is read from a shared slot.** `run_with_outcome` takes an `Fn` callback that runs before the event loop returns; a `Mutex<StartupOutcome>` lets `main` turn that into an exit code after `run` returns, which keeps the "only a started UI exits 0" rule testable without a window (`crates/desktop/src/tests.rs:278-288`).
- **Ports are thin OS adapters.** Each port maps one operating-system facility and converts failure into a `ui_gpui` error. There is no retry, cache or fallback in this crate.
- **Dev persistence problems are reported, not fatal.** The `TracingReporter` turns a corrupt or unreadable local state file into a warning so a developer can keep working; the factory already discards unusable state.

## Errors

| Type | Source | Handling |
| --- | --- | --- |
| `StartupFailure` | `prepare_data_dir`, `dev_local::install` | Passed to `show_startup_failure`, which logs it, renders `FatalSurface` and exits 1. |
| `app::AppError` | `UnifsAppBuilder::build` | Converted by `startup_failure` into a catalog message plus the stable code, then shown the same way. |
| `ui_gpui::Error` | `DesktopDialogs`, `DesktopClock` | Returned through the port trait. A dialog error is shown as a notice with the `ui.dialogs.failed` catalog message; a clock error is absorbed by the UI, which substitutes a zero timestamp. |
| Poisoned outcome mutex | The sink callback or the final read | Logged, and the process exits with 1. |

`show_startup_failure` never returns; its signature is `-> !`. `main` calls `std::process::exit` only for a non-zero status; on success it falls through and the process ends normally.

## Configuration and features

One Cargo feature: `dev-local-provider`, which enables the optional `provider-api` and `provider-local` dependencies (`crates/desktop/Cargo.toml:16-17`). It selects the `LocalDevelopment` profile, installs the dev factory, switches the database to its local flavor and makes `UI_PROVIDER` `ProviderId::Local`.

The crate reads configuration only through `app::load_config_from`. The values it consumes are:

- `gdrive.client_id` and `gdrive.client_secret`, through `loaded.gdrive`; without the dev feature they are passed to the builder.
- `local.authorize_delay_ms`, the dev-only authorization delay. `app` defaults it to 3 000 ms and rejects values above 3 600 000 ms; normal builds parse and validate it but do not use it.

Constants in this crate:

- `UI_PROVIDER` is `ProviderId::Local` for dev builds and test builds, `ProviderId::Gdrive` otherwise (`crates/desktop/src/main.rs:61-64`).
- Window size 700 by 360 (`crates/desktop/src/main.rs:51-59`).
- Dev provider: alignment 262 144, total 10 GiB, directory `local-provider`, legacy directory `mock-provider` (`crates/desktop/src/dev_local.rs:10-13`).
- Data entry names `unifs.sqlite` and `cache`.
- Log filter default `warn`.

Formats are described in [Configuration](../concepts/configuration.md).

## Testing

All desktop tests are unit tests inside the binary crate; there is no `tests/` directory.

- `crates/desktop/src/tests.rs` covers logging idempotence, data-directory creation and failure, exit-code mapping, and the catalog rendering of a startup error. Two tests drive the real core: `the_desktop_build_connects_a_local_account_through_the_real_core` builds `UnifsApp` over a `MemoryCredStore` and a temporary database, then submits `ConnectAccount` and `RemoveAccount` over the bus and asserts the terminal events. `a_relaunched_local_connect_keeps_the_interrupted_onboarding_surface` adds a `StableIdentityFactory` wrapper so a relaunch restores the same account, then asserts the duplicate connect fails with `app.account.exists` and that the boot surface is `InterruptedOnboarding`.
- `crates/desktop/src/ports/tests.rs` checks distinct request identifiers and the counter, and that the clock returns a positive timestamp.
- `crates/desktop/src/profile/tests.rs` checks directory names per platform, the separation of the two profiles, the fallbacks, that the cloud config path equals `app::config_path()`, and which profile `current()` selects for the compiled feature.
- `crates/desktop/src/dev_local/tests.rs` checks the one-time legacy directory migration, that a fresh directory is left alone, and that an existing new directory wins over a legacy one.

The tests need no window: the UI-facing parts are reached through `ui_gpui::boot::decide` and the port traits. Run:

```sh
cargo nextest run -p desktop
cargo nextest run -p desktop --features dev-local-provider
```

The second command also runs the two feature-gated profile tests that expect the development paths.

## Gotchas

- **The identifier counter does not build the identifier.** `next_request_id` increments `issued` and then returns a random version-4 UUID; the counter is observable only through the test helper (`crates/desktop/src/ports.rs:26-31`). Do not treat it as a sequence number.
- **`UI_PROVIDER` is `Local` in every test build.** The `cfg(test)` arm selects it even without the feature, so a test that reads the provider sees `Local` while the production build would see `Gdrive`.
- **`gdrive_configured` describes the config file, not the active factory.** It is computed before the dev-feature branch takes over, so a dev build with Drive credentials reports "configured" in the settings view while the local factory serves the accounts (`crates/desktop/src/main.rs:122`, `crates/ui-gpui/src/shell/settings_view.rs:123`).
- **The fatal window is unstyled.** `show_startup_failure` calls `gpui_kit::init` but not `ui_gpui`'s font installation or theme application, so the failure surface uses kit defaults.
- **Missing platform roots give asymmetric fallbacks.** Data goes under the temporary directory, config becomes a relative path such as `unifs` (`crates/desktop/src/profile.rs:47-59`). A launch with no `HOME` writes its config relative to the working directory.
- **`prepare_data_dir` creates the data directory only.** The `cache` path is returned but not created; writers create it on demand.
- **`pick_save_path` starts in the process working directory.** The suggested name is only the default file name, and the returned path is not validated or given an extension (`crates/desktop/src/ports.rs:51-60`).
- **No Google Drive section is not a startup error.** The app builds with no factory, and the failure surfaces later when a connect is attempted as `app.config.gdrive_missing`.
- **The release guard keys on `debug_assertions`.** `cargo build --release --features dev-local-provider` fails to compile by design; the guard cannot distinguish a release artifact from any other build without debug assertions.
- **Manual dev runs accumulate accounts.** The dev state lives in `<data>/local-provider/local-state` together with object blobs, and accounts persist until removed through the UI. Use the development profile, which is a separate directory from the cloud profile, for these runs.

# unifs-desktop specification

Version: 1.0

## 1. Purpose and boundaries

### 1.1 What this crate does

- The composition root binary: loads local configuration, starts `unifs-app`, builds the three presentation ports, and runs `unifs-ui-gpui::run`.
- Owns process-wide concerns: config file and data directory locations, the core lifetime, and the operating-system adapters that the UI is not allowed to touch.
- Chooses the production Google Drive factory only when a client identity is present.

### 1.2 What this crate must never do

- Contain domain, vault, storage, synchronization or rendering logic.
- Read or write the vault, database, credential store or provider APIs directly; only `unifs-app` does that.
- Block the GPUI thread on an operating-system prompt.
- Log or persist tokens, passwords, keys, recovery keys, authorization codes or file contents.
- Hard-code Google client credentials, database paths or tuning values.

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What crosses |
| --- | --- | --- |
| Depends on | `unifs-app` | Config loading, builder, `UnifsApp`, `CoreHandle`, `AppError` |
| Depends on | `unifs-ui-gpui` | `run`, `UiPorts`, the three port traits |
| Depends on (external) | `gpui-kit` | `App` and native path prompts for the dialog adapter |
| Depends on (external) | `tracing`, `tracing-subscriber` | Structured diagnostics on standard error |
| Depends on (external) | `unifs-types` | `RequestId`, `Timestamp` in the port implementations |
| Depends on (external) | `uuid` | Version-four request identifiers |
| Depended on by | none | It is the binary |

No other crate may depend on this crate.

### 2.2 Parent document sections

| Section | Role |
| --- | --- |
| technical-spec.md 3.1, 3.2 | Crate row and dependency rules |
| technical-spec.md 4.5, 4.6 | Configuration defaults and the runtime boundary |
| technical-spec.md 13 | Platform notes |
| technical-spec.md 17 phase 8 | Build order |
| specs/unifs-app.md 4.1, 4.2 | Builder and core lifetime |
| specs/unifs-ui-gpui.md 4.1, 4.2 | Run entry point and ports |

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| Composition root | The only place that knows every concrete adapter and starts the process |
| Data directory | The operating-system directory holding the SQLite database and the thumbnail cache |
| Config file | `config.toml` read by `unifs-app` |
| Dialog adapter | The `FileDialogs` implementation over GPUI's native prompts |

## 4. Public contract

The crate exposes no library API. Its contract is the process behavior:

| Operation | Input | Postconditions | Failures |
| --- | --- | --- | --- |
| main | process environment | Config loaded, warnings printed, core started, UI running | Startup errors print the stable app error code and exit with status one |
| port construction | none | Identifier, dialogs and clock adapters are installed in `UiPorts` | none |

## 5. Behavior

### 5.1 Startup sequence

1. Install the logging subscriber: standard error, no ANSI, filter from `RUST_LOG` through an environment filter, default `warn`. Initialization is idempotent.
2. Load `config.toml` through `unifs_app::load_config`.
3. Emit each configuration warning as a `warn` event with the warning's path, stable code and key. The file text is never printed.
4. Build `UnifsAppBuilder` with the parsed `AppConfig`.
5. Apply the Google Drive client identity only when both `gdrive.client_id` and `gdrive.client_secret` are present and non-empty; otherwise emit one `warn` event naming the config path and continue.
6. Resolve the data directory, create it, and configure the SQLite path and cache directory.
7. Build the core. A build failure is logged at `error`, shown in the startup window and exits non-zero.
8. Construct `UiPorts` with the desktop adapters and call `unifs_ui_gpui::run` with the core handle.
9. Keep the `UnifsApp` value alive for the whole process so the runtime and service tasks outlive the handle clones.

### 5.2 Paths

| Item | Location |
| --- | --- |
| Config file | `$XDG_CONFIG_HOME/unifs/config.toml`, else `~/.config/unifs/config.toml` on Linux; `~/Library/Application Support/Unifs/config.toml` on macOS; `%APPDATA%\Unifs\config.toml` on Windows |
| Data directory | `$XDG_DATA_HOME/unifs`, else `~/.local/share/unifs` on Linux; `~/Library/Application Support/Unifs` on macOS; `%LOCALAPPDATA%\Unifs`, else `%APPDATA%\Unifs` on Windows |
| Database | `unifs.sqlite` inside the data directory |
| Thumbnail cache | `cache/` inside the data directory |

Paths come from the process environment only; there are no command-line options in v1.

### 5.3 Adapters

| Port | Implementation | Behavior |
| --- | --- | --- |
| `IdentifierSource` | Atomic counter plus a version-four UUID | Every request gets a fresh identifier; the counter is diagnostic only |
| `FileDialogs` | GPUI `prompt_for_paths` and `prompt_for_new_path` | Returns a future; a cancelled prompt is absence and a platform or portal error is `ui.dialogs.failed`. Save prompts start in the process working directory |
| `Clock` | `SystemTime` since the Unix epoch | Millisecond timestamp; a pre-epoch or out-of-range clock is `ui.clock.failed` |

The dialog adapter never blocks the foreground executor. On Linux it uses whatever file chooser GPUI's platform layer provides, which is the XDG Desktop Portal when available.

### 5.4 Logging

- One subscriber writes to standard error with ANSI disabled.
- The filter comes from `RUST_LOG`; an absent or invalid value uses `warn`.
- Configuration warnings, the missing Drive identity and startup failures are log events; startup failures also reach the error window.
- No log line contains tokens, passwords, keys, recovery keys, authorization codes, redirect URLs with codes or file contents.

### 5.5 Shutdown and failure behavior

- The window close path ends the GPUI application; dropping `UnifsApp` stops the service and synchronization tasks and shuts the runtime down.
- Configuration and Drive warnings never prevent launch.
- A core build failure is fatal and reported by stable code.
- A data-directory creation or core database-open failure is fatal: the binary prints the path and reason to standard error, opens a minimal error window with the same detail, and exits with status one when the window closes. It never falls back to in-memory storage.

## 6. Testing

| Layer | Coverage |
| --- | --- |
| Unit | Request identifiers are distinct and counted; the desktop clock reads the system time; the data directory is created with its paths; a blocked data directory is a startup failure carrying the path; logging initialization is idempotent |
| Manual smoke | Linux launch, config path, missing Drive identity, dialog behavior with and without a portal, Google consent flow (section 10) |

The GUI adapters are not exercised by automated tests because they require a display and an operating-system prompt; the ports are covered by the UI crate's fake adapters instead.

## 7. Configuration

No value is defined here. Tuning comes from `unifs-app`'s config file; the Google client identity is the only setting interpreted by this crate.

## 8. Errors

| Situation | Behavior |
| --- | --- |
| Config warning | Printed to standard error; launch continues |
| Core build failure | Stable `AppError` code printed; exit status one |
| Data directory creation or database open failure | Detail printed to standard error and shown in a minimal error window; exit status one |
| Port failure | A stable UI code travels through the port and is rendered by the UI |

## 9. Known limitations and open decisions

| # | Limitation or decision |
| --- | --- |
| D2 | No command-line options for config path, data directory or a headless check |
| D3 | The binary is single-window and has no tray or background mode |
| D4 | The dialog adapter inherits GPUI's platform behavior; a missing Linux portal surfaces as `ui.dialogs.failed` rather than a bundled picker |

## 10. Manual smoke test

1. Place `config.toml` at the path in section 5.2 and launch with no Google identity. Expect the welcome screen and the `app.config.gdrive_missing` message on Connect account.
2. Add a Google Cloud desktop client identity and restart. Expect the consent browser flow and one connected account.
3. Create a vault, save the recovery keys, and exercise upload, download, rename, move and delete.
4. Remove the portal or run without a display service and confirm the file chooser failure is shown and the flow stays usable.
5. Lock and unlock the vault and confirm the session information and dashboard update.
6. Point the data directory at an unwritable location and confirm the error window shows the path and reason and the process exits non-zero.
7. Launch with `RUST_LOG=info` and confirm core and configuration events appear on standard error; launch without it and confirm only warnings and errors appear.

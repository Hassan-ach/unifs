# ui-gpui

## Purpose

`ui-gpui` is the desktop user interface: one main GPUI window plus a fatal fallback window, the boot and session screens, the five workspace destinations, the dialogs, the product theme and the shared components built on gpui-kit. It owns what the user sees and what the user typed, and nothing behind it.

It is not responsible for executing commands, answering queries, storing data, cryptography or provider I/O. It never imports `app`, `db`, `vault`, the providers or `crypto`; every backend action leaves the crate as a `protocol::Command` or `protocol::Query`, and every side effect the UI needs (time, dialogs, request identifiers, file sizes, environment paths) arrives through `UiPorts`. See [UI and core message bus](../concepts/ui-bus.md) and [Ports and injection](../concepts/ports-and-injection.md).

## Position in the workspace

Dependencies: [`protocol`](protocol.md) (commands, queries, events, `CoreHandle`, `ErrorDto`), [`types`](types.md) (identifiers and enums), `gpui-kit` pinned to `=0.11.0`, and `thiserror` for the port error enum. Dev-dependencies add `gpui-kit` with the `test-support` feature, `async-broadcast` and `async-channel` for the fake core.

[`desktop`](desktop.md) is the only dependent. It builds `UiPorts`, passes `app.handle()` as the `CoreHandle`, calls `ui_gpui::run_with_outcome`, and reads `StartupOutcome` to set the process exit status (`crates/desktop/src/main.rs`). It also reuses `fatal::detail_for` and `FatalSurface` to display failures that happen before the UI starts, in its own smaller window.

`ui-gpui` does not depend on [`app`](app.md); the two ends meet only at `protocol`. `scripts/check-dependency-rules.sh` enforces that.

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    protocol --> ui_gpui
    types --> ui_gpui
    ui_gpui --> desktop
    desktop["desktop"]
    protocol["protocol"]
    types["types"]
    ui_gpui["ui-gpui"]
```

## Main types and traits

| Name | Rustdoc link | Role |
| --- | --- | --- |
| `Workspace` | [struct.Workspace.html](../api/ui_gpui/shell/struct.Workspace.html) | Root view entity: boot surface, screens, intent map, operation list, tasks. |
| `StartupOutcome` | [enum.StartupOutcome.html](../api/ui_gpui/enum.StartupOutcome.html) | `Started`, or `Fatal { code, kind }` when no usable window opened. |
| `run_with_outcome`, `run` | [fn.run_with_outcome.html](../api/ui_gpui/fn.run_with_outcome.html), [fn.run.html](../api/ui_gpui/fn.run.html) | Enter the GPUI event loop, open the workspace window, report the outcome. |
| `window_options`, `fatal_window_options` | [fn.window_options.html](../api/ui_gpui/fn.window_options.html), [fn.fatal_window_options.html](../api/ui_gpui/fn.fatal_window_options.html) | Window bounds and minimum sizes for the workspace and the fatal surface. |
| `UiPorts` | [struct.UiPorts.html](../api/ui_gpui/ports/struct.UiPorts.html) | Bundle of injected ports plus the selected provider and optional metadata and environment. |
| `IdentifierSource` | [trait.IdentifierSource.html](../api/ui_gpui/ports/trait.IdentifierSource.html) | Allocates a `RequestId` for every submission. |
| `FileDialogs` | [trait.FileDialogs.html](../api/ui_gpui/ports/trait.FileDialogs.html) | File pick and save dialogs, returned as `DialogFuture`. |
| `FileMetadata` | [trait.FileMetadata.html](../api/ui_gpui/ports/trait.FileMetadata.html) | Size of a picked file before upload. |
| `Clock` | [trait.Clock.html](../api/ui_gpui/ports/trait.Clock.html) | Current `Timestamp` for status lines and operation ages. |
| `EnvironmentInfo` | [struct.EnvironmentInfo.html](../api/ui_gpui/ports/struct.EnvironmentInfo.html) | Config, data and cache paths plus the Google Drive flag shown in Settings. |
| `Error` | [enum.Error.html](../api/ui_gpui/error/enum.Error.html) | The three UI port failures with stable codes. |
| `Failure` | [enum.Failure.html](../api/ui_gpui/state/bus/enum.Failure.html) | Either a `ui_gpui::Error` or a protocol `ErrorDto`, normalized for display. |
| `Bus` | [struct.Bus.html](../api/ui_gpui/state/bus/struct.Bus.html) | Wrapper over `CoreHandle` that submits commands and queries with injected ids. |
| `UiState` | [struct.UiState.html](../api/ui_gpui/state/ui_state/struct.UiState.html) | Root-owned presentation choices: theme mode, layout profile, destination. |
| `Destination` | [enum.Destination.html](../api/ui_gpui/state/ui_state/enum.Destination.html) | Drive, Activity, Accounts, Security, Settings. |
| `SyncModel` | [struct.SyncModel.html](../api/ui_gpui/state/sync/struct.SyncModel.html) | Last sync state, revision and pending count; renders the status line. |
| `BootModel`, `BootSurface`, `decide` | [struct.BootModel.html](../api/ui_gpui/boot/struct.BootModel.html), [enum.BootSurface.html](../api/ui_gpui/boot/enum.BootSurface.html), [fn.decide.html](../api/ui_gpui/boot/fn.decide.html) | Pure boot decision from session state and account list. |
| `Onboarding`, `CreateVault` | [struct.Onboarding.html](../api/ui_gpui/onboarding/struct.Onboarding.html), [struct.CreateVault.html](../api/ui_gpui/onboarding/struct.CreateVault.html) | Connect progress and the create-vault form. |
| `Unlock`, `RecoveryUnlock` | [struct.Unlock.html](../api/ui_gpui/unlock/struct.Unlock.html), [struct.RecoveryUnlock.html](../api/ui_gpui/unlock/struct.RecoveryUnlock.html) | Password unlock state and the recovery-key unlock form. |
| `RecoveryKeys` | [struct.RecoveryKeys.html](../api/ui_gpui/recovery_keys/struct.RecoveryKeys.html) | Five keys held on screen until saved, in acknowledgment or confirmation mode. |
| `Dashboard` | [struct.Dashboard.html](../api/ui_gpui/dashboard/struct.Dashboard.html) | Storage stats, recovery copies, default encryption and session flags. |
| `Files`, `FilesDelegate` | [struct.Files.html](../api/ui_gpui/files/struct.Files.html), [struct.FilesDelegate.html](../api/ui_gpui/files/struct.FilesDelegate.html) | Drive state and the table delegate that renders a folder or search result. |
| `ThemeController`, `Palette` | [struct.ThemeController.html](../api/ui_gpui/theme/struct.ThemeController.html), [struct.Palette.html](../api/ui_gpui/theme/struct.Palette.html) | Terrazzo palette written onto the kit theme. |
| `LayoutTokens` | [struct.LayoutTokens.html](../api/ui_gpui/layout/struct.LayoutTokens.html) | Rem-based spacing and pane minimums. |
| `FatalSurface` | [struct.FatalSurface.html](../api/ui_gpui/fatal/struct.FatalSurface.html) | Window-sized startup failure notice with one Close button. |
| components | [index.html](../api/ui_gpui/components/index.html) | Product wrappers around kit primitives: display text, rules, registers, empty state, form field, status tag, error row. |

## How it works

This diagram shows the shell's main path: the boot probe selects a `BootSurface`, the workspace selects a `Destination`, and both request events and global events return to `Workspace`.

```mermaid
flowchart TB
    START["Workspace::start_boot"]
    APPLY["apply_boot"]
    MODEL["BootModel"]
    SURFACE["BootSurface"]
    GATE["BootSurface: FirstUse, InterruptedOnboarding, Unlock"]
    WS["Workspace"]
    DEST["Destination"]
    SUBMIT["Workspace::submit"]
    BUS["Bus"]
    CORE["CoreHandle"]
    REQ["apply_request_event"]
    GLOBAL["apply_global_event"]

    START -- "boot::load" --> APPLY
    APPLY -- "set_session, set_accounts, fail" --> MODEL
    MODEL -- "surface()" --> SURFACE
    SURFACE -- "FirstUse, InterruptedOnboarding, Unlock" --> GATE
    SURFACE -- "Workspace" --> WS
    WS -- "select()" --> DEST
    WS -- "user action" --> SUBMIT
    SUBMIT --> BUS
    BUS -- "submit, query" --> CORE
    CORE -- "RequestEvent" --> REQ
    CORE -- "GlobalEvent" --> GLOBAL
    REQ -- "intent match" --> WS
    GLOBAL -- "session, sync, accounts" --> WS
```

### Startup

`run_with_outcome` (`crates/ui-gpui/src/lib.rs`) initializes gpui-kit, registers the bundled fonts, applies the theme, then opens the workspace window through `gpui_kit::open_window` with `Workspace::new`.

If the window cannot be created it reports `StartupOutcome::Fatal` with code `ui.window.open` and kind `Bug`, then tries to open a second, smaller window holding a `FatalSurface`. If that also fails it calls `cx.quit()`. The outcome callback runs once, before the event loop returns, so the caller can read it afterwards.

`Workspace::new` builds the unlock input, the files table, the search input, key bindings and menus, constructs all screen state, then starts the boot load, the global event loop, and the workspace focus. It also registers `on_window_should_close` so the native close goes through the same policy as Quit.

### Boot

`start_boot` runs `boot::load` on a spawned task: `GetSessionState`, then `ListAccounts`. The result is applied through `apply_boot`, which ignores any answer whose generation is not the current `data_generation`.

`BootModel::surface` returns, in order of precedence: `Failed` when a load failed, otherwise the pure decision of `boot::decide`:

- no session yet, or no vault and no account list → `Loading`
- no vault and an empty account list → `FirstUse`
- no vault and at least one account → `InterruptedOnboarding`
- locked → `Unlock`
- unlocked → `Workspace`

An unlocked session immediately loads the dashboard (`GetStorageStats`, `GetRecoveryStatus`, `GetSettings`, `GetOperations`) and, when the destination is Drive, the file listing. A locked session focuses the password field. A retry button on the failure surface calls `start_boot` again.

### Commands and intents

Every command goes through `Workspace::submit` (`crates/ui-gpui/src/shell/commands.rs`). It asks `Bus` for a request id, records the `Intent` next to the id, records a `UiOperation`, and spawns a task that drains the request's `RequestEvent` stream until a terminal event.

`apply_request_event` maps the pair `(Intent, CommandResult)` to concrete state: finishing onboarding, storing the unlocked vault id and envelope revision, presenting new recovery keys, closing a form, refreshing a listing, or writing an error into the form that started the command. A request whose result does not match its intent still updates the operation record and the operation state; the intent match falls through to a no-op.

A submission that fails before reaching the core (bus full, closed, identifier exhausted) is routed straight to the originating form and never becomes an operation.

### Global events

`start_events` drains `CoreHandle::event_receiver` for the life of the window:

- `VaultUnlocked` and `VaultLocked` switch the session, bump `data_generation`, focus the right field, and clear UI-held secrets on lock.
- `SyncStateChanged` feeds `SyncModel` with the clock reading.
- `RecoveryStatusChanged` updates the recovery copy count used by Accounts and Security.
- `AccountStatusChanged` patches the matching account row, or re-queries the list when the account is unknown.
- `FileFlagged` adds the file to the session flag list.
- `OperationProgress` updates a local operation's progress.

When the event channel closes, the workspace sets `events_closed` and shows a banner that asks for a restart; the loop ends. When the channel overflows, it resets the files flag and re-runs the boot load instead.

### Screens and rendering

`Render for Workspace` picks the boot surface and wraps it under the title bar. The workspace body is a sidebar with the five destinations, a destination heading, the active destination, and a status bar showing the sync line and the active operation count.

Actions (`ShowDrive`, `Search`, `NewFolder`, `RenameSelected`, `DeleteSelected`) are bound globally but gated on `workspace_ready`: the boot surface must be `Workspace` and no recovery dialog, move picker or mutation form may be open. The same gate keeps shortcuts from acting on the welcome and unlock screens.

Destination screens: Drive renders the file table with breadcrumb, search, upload/download/move/delete/details actions, the mutation form, the move picker, the upload form, and the session flagged list. Activity prefers the authoritative operation list from the core and falls back to the local session list. Accounts renders account rows, connect/disconnect/reconnect/typed remove and the storage summary. Security renders recovery copy status and the change-password, regenerate-keys and rotate-key forms. Settings renders the default encryption radio pair, session diagnostics and environment paths.

Dialogs are opened on the window, not the entity: the recovery key dialog, the close warning, the delete confirmation, reconnect and disconnect confirmations, and the operation detail dialog.

### Closing

`request_close` (`crates/ui-gpui/src/shell/close.rs`) collects blockers: any active command other than `CancelOperation`, and any unsaved recovery keys on screen. With blockers it opens a warning dialog and returns `false`. Without blockers it drops UI key copies and returns `true`. `request_quit` calls the same function and quits when it allows the close.

`drop_ui_key_copies` clears the recovery keys, the create form, the upload selection, the connect request and the security form, bumps `Security::generation`, and clears the unlock input.

## Key design decisions

- **One `Bus` in front of `CoreHandle`.** It injects request ids from a port instead of generating them inside the UI, so tests can predict ids and the UI has a single place that turns protocol errors into `Failure`.
- **An `Intent` value per request instead of a closure per request.** One event handler owns every outcome, so result handling is visible in one file and there is no captured state to keep alive.
- **Generation counters instead of cancellation.** `data_generation` guards boot, dashboard, account list and file detail; `files_generation` guards listings and searches. A late answer from an earlier generation is discarded (`crates/ui-gpui/src/shell/boot_flow.rs`, `files_view.rs`).
- **Boot decision is a pure function.** `boot::decide` is tested without a window; `BootModel` only stores the two inputs and a failure.
- **`Failure` normalizes both sides.** A UI port error and a protocol `ErrorDto` expose the same `code`, `kind` and catalog message, so screens never branch on the error source.
- **Recovery keys cannot be dismissed by accident.** The keys dialog disables overlay close, keyboard close and the close button, and the window close policy treats unsaved keys as loss.
- **Acknowledgment vs confirmation.** Create and rotate hand the keys over for acknowledgment (`Done`); regeneration and recovery unlock ask the user to confirm that they saved the new set, since old copies may then be deleted (`I saved the keys`). The distinction is a field on `RecoveryKeys`.
- **Security answers are generation-checked.** A password change or key rotation that finishes after its form was replaced must not write into the new form; `security_requests` stores the form generation per request.
- **Theme is applied mode-first.** A mode change reloads the registered kit theme over edits made in the same closure, so `ThemeController::apply` switches the mode and then writes the palette (`crates/ui-gpui/src/theme.rs`).
- **Fonts are static instances, not variable fonts.** The pinned text backend may render only the default instance, and the Linux font database can reject a face silently, so `fonts::install` re-checks the family list after registration.
- **UI components wrap kit primitives.** `components` owns display text, rules, registers, form fields, status tags and the error row so screens do not restyle kit internals.

## Errors

`ui_gpui::Error` has three variants: `IdentifiersExhausted` (`ui.identifiers.exhausted`), `DialogsFailed` (`ui.dialogs.failed`) and `ClockFailed` (`ui.clock.failed`). All report `ErrorKind::Transient`.

`Failure` wraps either that enum or a boxed `ErrorDto`. Its `message` looks the text up in `catalog`, its `kind` comes from the enum or the DTO, and `Failure::protocol` converts a `ProtocolError` into the bus variant.

`catalog::message_for_parts` resolves a message in three steps: an exact code entry, then an engine namespace prefix (`types`, `support`, `vfs`, `storage`, `crypto`, `vault`, `sync`, `db`, `media`, `credstore`, `oauth`, `provider`), then the `ErrorKind` fallback. `GENERIC_MESSAGE` is the last resort. `ui.*` codes are not namespaces and need an explicit entry.

How callers handle failures:

- Boot and dashboard failures become `BootSurface::Failed` or the dashboard failure alert.
- Submission failures go back to the form that started the command, or to a notice when the command has no form.
- Request failures go to the matching intent: a wrong password stays beside the unlock field, `app.recovery.*` stays beside the recovery key field, a cancelled connect becomes a notice, and other failures become an `Alert`.
- A failed download with kind `Integrity` or code `app.file.flagged` re-queries the file and adds it to the flagged list.
- A failed password change that is not `app.vault.invalid_password` is reported as possibly successful: the form closes and the notice tells the user to try the new password first.
- A closed event stream is not retried; the user is told to restart.

The fatal surface shows the catalog message and the code only. `fatal::detail_for` never includes file paths or provider text, and a test asserts it.

## Configuration and features

The crate has no Cargo features and reads no configuration keys. Values that would otherwise be configuration arrive as data:

- `UiPorts::provider` selects the provider id sent with `ConnectAccount`.
- `UiPorts::environment` supplies the config, data and cache paths and the `gdrive_configured` flag for Settings.
- `UiPorts::metadata` supplies upload sizes; without it the upload summary reads `size unavailable`.

Tunable constants live in code: window `1280×800` with minimum `1024×700`, fatal window `720×360` with minimum `480×240`, at most 64 stored tasks (`crates/ui-gpui/src/shell/mod.rs::push_task`), at most 100 local operations (`crates/ui-gpui/src/shell/transfers.rs::record_operation`), display text at 30 px on a 36 px line, and the layout defaults `rem = 16`, `content_min_rem = 24`, `detail_min_rem = 16`, `sidebar_rem = 14`.

## Testing

Pure logic is tested without a window: the boot decision, the error catalog, kind and namespace fallbacks, sync labels and durations, byte formatting, layout scaling, the UI state setters, font embedding, and the palette contrast floors (4.5:1 for text, 3:1 for control borders).

Screen behavior uses `#[gpui_kit::test]` with `TestAppContext`. `crates/ui-gpui/src/testing.rs` provides `FakeCore`, `FakeIdentifiers`, `FakeDialogs`, `FakeMetadata` and `FakeClock`:

- `FakeCore` builds a real `CoreHandle` over async channels, scripts query replies and command event scripts, can hold a terminal event to keep a request in flight, and exposes the received commands and queries. `pump` drains the channels; tests call it together with `run_until_parked`.
- `FakeIdentifiers` can hand out fixed ids, generate a sequence, or be exhausted.
- `FakeDialogs` returns preset picks or a failure; `FakeClock` moves and can fail once; `FakeMetadata` returns preset sizes.

Tests render a frame and assert on element ids and text through `try_find` / `find`; helpers such as `wait_for_surface`, `wait_for_files`, `wait_for_path` and `wait_for_value` loop up to 400 times over `run_until_parked` and `pump`. Shell tests are split by area under `crates/ui-gpui/src/shell/tests/` (boot, close, events, files, settings, transfers). Elements intended for assertions carry `test_support()`.

Run the crate's tests with:

```sh
cargo nextest run -p ui-gpui
```

## Gotchas

- **Two generation counters, two scopes.** `data_generation` is bumped on lock, unlock and overflow; `files_generation` only on listings and searches. A screen that mixes both must check the right one or an old answer will land.
- **Submission and request failures are different paths.** Errors before the core reaches the form directly; errors after it travel through the intent map. New commands must handle both or the form will stay in its loading state.
- **Intent matching is not exhaustive by construction.** Several `(Intent, CommandResult)` pairs fall through to `_ => {}`. `ConnectAccount` is stricter: any completion other than `AccountConnected` is reported as `RequestStreamClosed`.
- **`Bus` retries a full bus exactly once.** The second `CommandBusFull` or `QueryBusFull` is returned as a failure, not retried further.
- **`ensure_files` latches before the query.** `files_loaded` is set to `true` before `ListFolder` runs, so a failed first listing is recovered with the Retry button, not by re-entering Drive.
- **The status bar trusts the clock.** A clock failure falls back to `Timestamp { unix_ms: 0 }`, which can render a "Synced … ago" line measured from the Unix epoch.
- **The recovery dialog flag depends on the window.** `present_recovery_keys` sets `recovery_dialog_open` from whether `update_window` succeeded; if the window is gone the keys stay in `recovery` and Security offers "Show recovery keys".
- **Unlock input clearing needs a window.** `clear_unlock_input` is a no-op when the window handle is already gone, which is why it is allowed to fail during shutdown.
- **Theme and layout controls are not wired.** `UiState::set_theme_mode`, `UiState::apply_theme`, `LayoutSpec` and `LayoutTokens` are only exercised by tests; the palette is applied once at startup and there is no light/dark control or density switch in the UI.
- **Most shared components are test-only consumers.** The shell uses `FormField` and `ErrorRow`; `SectionHeader`, `Rule`, `Register`, `RegisterRow`, `EmptyState`, `StatusTag` and `DisplayText` are currently rendered only by the showcase in `crates/ui-gpui/src/components/tests.rs`.
- **`ports::suggested_file_name` has no caller.** The download path passes the node name to `pick_save_path` directly.
- **Default destination is Activity**, not Drive, and `Ctrl+F` switches to Drive before focusing the search field.
- **Closing treats every active command as lossy except cancellation.** The close warning names only two cases: a running operation and unsaved recovery keys.
- **One window, no background mode.** There is no tray, no second window and no password-at-launch control; these are recorded in `KNOWN_ISSUES.md`.
- **Headless tests cannot press the native window close button.** They call `request_close` directly; the real button stays part of manual testing (`KNOWN_ISSUES.md`).

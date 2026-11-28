# unifs-ui-gpui

Crate specification for the GPUI user interface. Companion to technical-spec.md
sections 3.1, 3.2, 3.3, 4.1, 4.3, 4.5, 4.6, 5, 13, 14 and 17, blueprint.md
sections 4, 11, 13, 14, 17, 18, 20 and 22, specs/unifs-protocol.md, and
specs/unifs-app.md.

This document supersedes the decision record it was written from. Every decision
in that record is carried into sections 4 through 14.

---

## 1. Purpose and boundaries

### 1.1 What this crate does

- Renders the five first-release surfaces: dashboard, files, accounts, security
  and settings, inside one sidebar workspace window.
- Drives the core only through `unifs-protocol`: commands through envelopes,
  queries through one-shot replies, global events through the broadcast.
- Maps stable error codes to English messages, with kind and unknown-code
  fallbacks; it never displays raw provider text.
- Owns the interface copy catalog, the request identifier policy, the operation
  and sync display models, and the boot, onboarding, unlock and recovery-key
  flows.
- Injects the three presentation ports: request identifiers, file dialogs and
  the clock.

### 1.2 What this crate must never do

- Depend on an engine crate, a provider, the app, the desktop binary or tokio
  (technical-spec.md 3.2 rule 2).
- Reach the filesystem, network, credential store, browser, OS clock or OS RNG
  directly. The desktop composition root supplies adapters.
- Re-implement core policy: password and recovery-key validation, placement,
  retry, rebase, journal transitions and integrity decisions stay in the core.
- Log anything. There is no `tracing` dependency; failures surface visually.
- Put a secret on the global event path, in copy, in an element identifier, in a
  tooltip or in a test snapshot beyond the masked field and the recovery-keys
  surface.
- Panic, use `unwrap`, `expect` or `unsafe` outside tests.
- Contain comments, rustdoc or specification citations in code.

---

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What crosses |
| --- | --- | --- |
| Depends on | `unifs-protocol` | Every bus DTO, `CoreHandle`, error DTO, secret string |
| Depends on | `unifs-types` | Identifiers, enums, `Timestamp`, `ErrorKind` |
| Depends on (external) | `gpui-kit` | GPUI, base behavior, themed components, assets |
| Depends on (external) | `thiserror` | The crate error enum |
| Test support only | `async-channel`, `async-broadcast` | The in-crate `FakeCore` and its endpoints; dev-dependencies only |
| Depended on by | `unifs-desktop` | The `run` entry, `UiPorts`, and the window view |

No workspace dependency is added without approval (AGENTS.md). The exact
`gpui-kit` pin and its `test-support` dev-dependency feature are fixed by
technical-spec.md 17 and the lockfile.

### 2.2 Parent document sections

| Section | Role |
| --- | --- |
| technical-spec.md 3.1, 3.2 | Crate row, UI isolation, ports and adapters |
| technical-spec.md 4.1, 4.3, 4.5, 4.6 | Injected time and identifiers, error kinds, configuration, runtime boundary |
| technical-spec.md 5 | Bus shape, envelopes, events, progress |
| technical-spec.md 13, 14, 17 | Platform notes, test layers, phase 8 order |
| blueprint.md 4, 13 | Password and recovery flows |
| blueprint.md 17, 18 | Required screens and first-release behavior |
| blueprint.md 22 | Permanent delete and documented limitations |
| specs/unifs-protocol.md 4 through 9 | Message catalogs, secrets, thumbnail reply, errors |
| specs/unifs-app.md 6, 7, 10.8 | Query dispatch, events, launch session restore |

Out of scope: engine algorithms, provider wire contracts, vault formats, crypto
formats, database schema, window-decorations per platform, and the desktop
adapters themselves.

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| Boot surface | The first view chosen from the session state and the account list. |
| Destination | One sidebar workspace screen: Dashboard, Files, Accounts, Security, Settings. |
| Submission | One logical command: fresh request identifier, one envelope, one operation record. |
| Operation record | The UI view of one submission: identifier, kind, state, last progress, cancel affordance. |
| Transport retry | A second attempt to enqueue the same submission after a full bus, reusing its identifier. |
| Query token | A generation number attached to a query; a reply with an older token is discarded. |
| Session model | The local mirror of `NoVault`, `Locked` or `Unlocked`, seeded by `GetSessionState` and updated by events. |
| Error catalog | The fixed map from stable code to English message plus kind fallback. |
| Copy catalog | The in-crate English strings keyed by stable intent. |
| Recovery-keys surface | The one-time display of five recovery keys with a mandatory saved confirmation. |
| Flagged list | Session-retained rows produced by `FileFlagged`; empty after relaunch (known limitation G2). |
| Known limitation | A first-release gap recorded in section 14 and surfaced honestly in copy. |

---

## 4. Public contract

### 4.1 Entry point

| Operation | Input | Output | Postconditions | Errors |
| --- | --- | --- | --- | --- |
| run | `CoreHandle`, `UiPorts` | never returns normally | Starts the GPUI application, initializes gpui-kit once, opens one window (minimum 900×600, default 1200×800), runs the boot queries and renders the boot surface | none; port failures render in the window |

The desktop composition root starts `unifs-app`, obtains the handle, constructs
`UiPorts` with its adapters, and calls `run`. The UI never constructs a core.

### 4.2 Ports

| Port | Operation | Input | Output | Errors |
| --- | --- | --- | --- | --- |
| `IdentifierSource` | next_request_id | none | fresh `RequestId` | `ui.identifiers.exhausted`, kind `Transient` |
| `FileDialogs` | pick_files | none | optional list of local paths | `ui.dialogs.failed`, kind `Transient` |
| `FileDialogs` | pick_save_path | suggested file name | optional local path | `ui.dialogs.failed`, kind `Transient` |
| `Clock` | now | none | `Timestamp` | `ui.clock.failed`, kind `Transient` |

A cancelled picker returns absence, not an error. The ports are supplied once at
construction and stored as `Arc` handles; no screen creates one.

### 4.3 Error type

One `thiserror` enum, `ui::Error`, with exactly the three port variants. Every
variant carries its stable code and its stable kind. Bus errors are displayed as
received through `ErrorDto` and are never wrapped in `ui::Error`. A protocol
constructor failure or a closed endpoint is rendered with the protocol code and
kind from `ErrorDto::from_protocol_error`.

### 4.4 Screens and overlays

| Surface | Composition owner | Contract |
| --- | --- | --- |
| Boot | `boot` | Loading, first-use welcome, interrupted onboarding, unlock gate, workspace, or a boot error with retry |
| Sidebar workspace | `shell` | Five destinations, stable selection, status bar, menu bar, destination actions |
| Dashboard | `dashboard` | Stats, per-account usage, recovery status, encryption default, flagged files, activity, empty and loading states |
| Files | `files` | Folder listing, breadcrumb navigation, search, per-file badges, thumbnails, upload, download, new folder, rename, move, delete |
| Accounts | `accounts` | List, connect, disconnect, remove, reconnect |
| Security | `security` | Password change, recovery-key regeneration, vault-key rotation, pending recovery confirmation |
| Settings | `settings` | Encryption default, session information, hidden launch mode |
| Recovery keys | `recovery_keys` | One-time key display, copy per key and all, saved confirmation |
| Confirmations and inputs | local `components` | Alert dialogs that name the object, input dialogs, folder picker |

### 4.5 Module map

| Module | Responsibility |
| --- | --- |
| `catalog` | Error catalog, kind fallbacks, English copy keyed by stable intent |
| `ports` | The three port traits and their `Arc` bundles |
| `components` | Locally composed kit primitives shared by screens |
| `shell` | Root view, sidebar, status bar, menu bar, routing, global subscriptions |
| `boot` | Boot queries, boot-surface decision, retry |
| `onboarding` | Connect account, create-or-restore choice, interrupted onboarding |
| `unlock` | Password and recovery-key unlock forms |
| `recovery_keys` | One-time keys surface and confirmation state |
| `dashboard` | Dashboard model and view |
| `files` | Listing, search, thumbnails, upload, download and mutations |
| `accounts` | Account list and lifecycle commands |
| `security` | Password, recovery and rotation commands |
| `settings` | Encryption default and session information |
| `operations` | Operation records, progress, cancellation, status-bar activity |
| `state` | Bus bridge, session model, account cache, sync model, error value, load states |

A file may move between modules without changing the module name; public paths
listed here stay stable.

---

## 5. Data and state

### 5.1 Bus bridge

- One `CoreHandle` clone lives in `state::Bus` with the identifier source.
- A submission takes a fresh identifier, builds an envelope, enqueues it and
  returns the handle and identifier. On a full bus the same envelope is retried
  once with the same identifier; a second full bus surfaces the protocol error.
- A command task reads the per-request stream until the terminal event. Progress
  updates the operation record; the terminal event updates it and triggers the
  refresh named by the command's screen.
- A query task awaits exactly one reply, then delivers it with its query token.
  A stale token, a closed stream or a full query endpoint becomes a displayed
  error with a retry action where the surface has one.
- Envelopes are serialized by the protocol crate; this crate never encodes.

### 5.2 Global events

One task owns the global receiver and loops until the window closes:

| Event | Effect |
| --- | --- |
| `VaultUnlocked` | Session becomes unlocked with the vault identifier; the workspace loads |
| `VaultLocked` | Session becomes locked; secrets and workspace child state are dropped |
| `SyncStateChanged` | Store sync state, last synchronized revision, pending local changes and the clock arrival instant |
| `AccountStatusChanged` | Update the matching account row or trigger `ListAccounts` |
| `RecoveryStatusChanged` | Update the recovery status model |
| `FileFlagged` | Append or replace the flagged row on the dashboard |
| `OperationProgress` | Update the operation record when the per-request stream is not authoritative |
| Overflow | Treat all cached projections as stale, discard query tokens, re-run the boot queries and the active destination query |

### 5.3 Session and boot

- The launch queries are `GetSessionState` and `ListAccounts`, in that order.
- `NoVault` with no accounts is the first-use welcome.
- `NoVault` with accounts is interrupted onboarding and routes to the
  create-or-restore choice, never to the unlock gate.
- `Locked` is the unlock gate.
- `Unlocked` enters the workspace even when no `VaultUnlocked` event reached the
  UI, because the launch event may precede subscribers.
- A failed launch query is a boot error with a retry action; it is not silently
  treated as `NoVault`.
- `VaultUnlocked` and `VaultLocked` are authoritative after boot.

### 5.4 Operations

- One record per submission, keyed by request identifier, holding kind, state,
  last progress, start instant from the clock, and whether cancellation is
  offered.
- States mirror `OperationState`; a terminal failure also stores the `ErrorDto`.
- The dashboard activity list shows recent records newest first; the status bar
  shows the count of running records and the most recent progress line.
- Cancellation sends `CancelOperation` targeting the record identifier and is
  offered only while the record is pending or running.
- The UI never removes a record because the core's bounded registry dropped it;
  its own list is bounded to the most recent 100 submissions.

### 5.5 Sync display

`SyncStateChanged` stores the state and the arrival instant from the clock. The
status bar shows the state name at all times and appends “Synced <duration> ago”
only when a last synchronized revision and an arrival instant exist. The
duration is computed from the clock when the bar renders; no timer resource is
introduced, and the bar refreshes on the next event or user interaction. Before
any event the bar shows the state alone.

### 5.6 Accounts cache

`ListAccounts` seeds the cache. `AccountStatusChanged` updates one row; a missing
row triggers a fresh `ListAccounts`. Adds and removals trigger a fresh list. The
cache keeps the core order.

### 5.7 Recovery status and keys

`GetRecoveryStatus` and `RecoveryStatusChanged` update copies present and total.
A command result that carries an optional recovery-key set (`VaultCreated`,
`VaultUnlocked`, `VaultKeyRotated`, `RecoveryKeysRegenerated`) opens the
recovery-keys surface and holds the keys in memory until saved confirmation.
Until `ConfirmRecoveryKeysSaved` succeeds, Security shows an awaiting-saved
state and the keys surface can be reopened from that state; the keys are dropped
after confirmation or when the workspace locks.

### 5.8 Thumbnails

Image nodes with `has_thumbnail` request `GetThumbnail` by node identifier. The
reply bytes feed the kit image element with the aspect ratio preserved. A failed
or absent reply falls back to the kind icon and does not fail the listing.
Requests are cached per node for the session and dropped on lock; a stale token
is discarded.

### 5.9 Load states

Every list-bearing surface uses one of: `Loading`, `Ready(data)`, `Empty`,
`Failed(ErrorDto, retry)`; a refresh keeps previous data visible with a quiet
loading indicator. A failed refresh does not erase usable previous data.

---

## 6. Behavior

### 6.1 Onboarding

- The welcome explains the product in one sentence and offers `Connect account`
  as the default action.
- Connect submits `ConnectAccount` with no reconnect identifier, disables the
  action while in flight, and shows progress from the per-request stream.
- Success routes to the create-or-restore choice when the session has no vault.
- The choice is a new vault or restore existing data.
- A characteristic create failure (vault already exists) routes to restore; a
  characteristic restore failure (not found) routes to create. Both surfaces
  keep their explanatory copy and never rewrap core text.

### 6.2 Vault creation and recovery keys

- The form asks for a password and a confirmation, both masked; presence and
  equality are checked locally, and all semantic validation stays in the core.
- The encryption-default switch is included with its current default from
  `GetSettings`.
- Submit is disabled while in flight; a local mismatch is shown beside the
  confirmation field.
- `CreateVault` success with keys opens the recovery-keys surface.
- The surface states that the keys are shown once, lists five copyable rows,
  offers copy-all, and requires an explicit saved confirmation.
- Confirm sends `ConfirmRecoveryKeysSaved`; success enters the workspace; failure
  stays on the surface with the error and retry.
- Dismissing without confirming is allowed only into a locked or
  awaiting-confirmation state, never into an unlocked workspace that pretends the
  keys were saved.

### 6.3 Unlock

- The password form renders one masked field, focused on open, with Enter as the
  default commit.
- `UnlockVault` success enters the workspace; an invalid-password failure is
  shown beside the field and preserves the input.
- A non-invalid-password failure is shown as a full error with retry.
- The recovery-key path links to the recovery unlock form: recovery key and new
  password with confirmation, then `UnlockWithRecoveryKey`.
- Recovery success with keys opens the recovery-keys surface; confirmation is
  required before the workspace treats the replacement as saved.

### 6.4 Shell

- One sidebar with the five destinations in this order: Dashboard, Files,
  Accounts, Security, Settings.
- Selection has a persistent selected treatment; keyboard focus is visible.
- The status bar shows sync state and running operations.
- The menu bar mirrors the command set for File, Edit, View and Help. Bindings
  are registered before menus. Keys: Enter commits a dialog, Escape dismisses
  the topmost surface and restores focus, F2 renames, Delete deletes, Ctrl+F
  focuses search, Ctrl+Shift+N creates a folder.
- Each destination exposes its actions in a consistent toolbar position.
- The window minimum is 900×600; the sidebar keeps a stable minimum and the work
  area takes the remaining width.

### 6.5 Dashboard

- Summary tiles: total accounts, total used and available capacity, recovery
  copies present out of total, encryption default.
- Per-account usage rows name the account role and show used and total when
  known.
- Recovery status offers a route to Security when copies are missing or
  confirmation is pending.
- Flagged files list rows for this session only, with the file name and reason;
  `GetFile` enriches the reason. The empty state explains that flags appear when
  a file is found flagged at upload or access time.
- Activity list shows the UI operation records with kind, state, progress and a
  cancel affordance for running operations.
- Loading and failure states follow section 5.9.

### 6.6 Files

- The root folder is the nil UUID. The initial listing is `ListFolder` for that
  identifier.
- Breadcrumb rows are domain identifiers; the root is named `My files`.
- Double activation of a folder navigates into it; breadcrumb activation
  navigates to an ancestor.
- Columns are stable: thumbnail-or-kind icon, name, size, protection, split and
  integrity. Size is right-aligned; no timestamp or hash column exists (known
  limitation G1).
- A row shows a protection badge from the encryption mode, a split badge when
  the part count exceeds one, and an integrity indicator from node status and the
  flag reason.
- Search submits `Search` on Enter only, shows the result set in the same table
  with the query named, and clearing the field returns to the folder listing.
- Upload uses `pick_files`; an empty selection is a no-op. The submission reports
  progress, supports cancel, and refreshes the listing on success.
- Download uses `pick_save_path`; success reports the written byte count; an
  integrity failure shows the error and marks the row flagged.
- New folder, rename, move and delete are row and menu commands. Delete uses an
  alert dialog naming the file or folder and performs permanent deletion after
  confirmation.
- Move uses a folder picker that lazy-loads `ListFolder` from the nil root and
  excludes the moved node's own subtree.
- Core validation failures are displayed as received.

### 6.7 Accounts

- The list shows provider, display identifier, role, status, capacity and usage.
- Connect more submits `ConnectAccount` without a reconnect identifier.
- Disconnect asks for confirmation, then submits `DisconnectAccount` and keeps
  the row with its disconnected status.
- Remove asks for confirmation naming the account and explaining the
  consequences, then submits `RemoveAccount`.
- Reconnect submits `ConnectAccount` with the account identifier.
- The master account row explains that removing it moves the vault to another
  account when one is available.

### 6.8 Security

- Password change asks for the current password and the new password twice, then
  submits `ChangePassword`.
- Recovery-key regeneration asks for the password, submits
  `RegenerateRecoveryKeys`, and opens the recovery-keys surface on success.
- Vault-key rotation asks for the password, warns that old-key snapshots and
  copies are deleted, submits `RotateVaultKey`, and opens the recovery-keys
  surface on success.
- A pending saved confirmation is a persistent warning with a route to the keys
  surface.
- All three surfaces disable submission while in flight and show failures beside
  the relevant field or as a full error.

### 6.9 Settings

- Encryption default uses a kit switch and submits `SetEncryptionDefault` on
  change; the switch shows the last confirmed value while in flight and reverts
  on failure with the error shown.
- Session information shows the vault identifier, vault revision, envelope
  revision when known, unlock method and lock state.
- The password-at-launch setting is hidden in v1 (decision B20).
- Snapshot and backup status is limited to sync state and the last synchronized
  revision (blueprint 17.5 known limitation).

### 6.10 Global failures

- Asynchronous failures that are not tied to a field push a kit notification
  with the catalog message; the destination keeps its own inline error where one
  exists.
- An event overflow triggers a full re-query as described in 5.2.
- A closed command, query or event endpoint is a composition bug shown as a
  persistent banner with a retry that reissues the boot queries.

### 6.11 Keyboard, focus and accessibility

- Every command is reachable without a pointer, through the menu, a visible
  button or a documented shortcut.
- Dialogs trap focus, Escape dismisses the topmost surface and focus returns to
  the trigger.
- Icon-only buttons carry an accessible name and a tooltip.
- Tab order follows visual order; lists and tables implement their component's
  keyboard navigation.
- Status is never communicated by color alone: badges carry text, integrity uses
  text and an icon, and progress carries a value.

### 6.12 Secret privacy

- Passwords and recovery keys exist only in masked inputs, the recovery-keys
  surface and the `SecretString` sent to the core.
- Secrets are never written into element identifiers, tooltips, notifications,
  copy, error messages or test snapshots.
- The recovery-keys surface lives only while the session is unlocked; locking
  drops the values.
- A test with canary values asserts that no rendered label, tooltip, notification
  or accessible name contains them outside the allowed surfaces.

---

## 7. Errors

### 7.1 Catalog rules

- The catalog covers every `protocol.*` and `app.*` code named by
  specs/unifs-protocol.md and specs/unifs-app.md, plus the three `ui.*` codes.
- It also covers every engine code namespace the core can forward (`vfs.*`,
  `sync.*`, `storage.*`, `crypto.*`, `vault.*`, `provider.*`, `db.*`,
  `media.*`, `credstore.*`, `oauth.*`, `support.*`, `types.*`) with a
  namespace message plus the kind fallback. Individual engine codes may share
  the namespace message; the protocol, app and UI codes each carry their own.
- An unknown code falls back to the message for its kind (`Transient`,
  `RateLimited`, `AuthExpired`, `QuotaExceeded`, `NotFound`, `Integrity`,
  `Conflict`, `UserActionRequired`, `Bug`).
- An unknown code with no catalog entry and no kind fallback shows a generic
  message.
- Messages are complete sentences where they explain a failure; they name what
  failed and a recovery action when one exists. No code, stack, token or provider
  text is shown.

### 7.2 Display placement

| Failure | Placement |
| --- | --- |
| Field validation | Beside the field |
| Command rejection in a dialog or form | Inside that surface, above the actions |
| Listing or detail query failure | In the surface body with retry |
| Asynchronous global failure | Notification |
| Endpoint closed | Persistent banner |
| Boot query failure | Boot error with retry |

---

## 8. Configuration

| Concern | Owner |
| --- | --- |
| Minimum and default window size | This crate, constants in the shell |
| Sidebar width bounds | This crate |
| Request identifier generation | Injected `IdentifierSource` |
| Time for sync display | Injected `Clock` |
| File and save paths | Injected `FileDialogs` |
| Progress rate, channel capacities, poll interval | Core configuration; never read by the UI |
| Protocol version | `unifs-protocol` |

The UI reads no file, environment variable or core configuration source.

---

## 9. Security and privacy

| Rule | Detail |
| --- | --- |
| Secrets in transit | `SecretString` only; zeroized by the protocol type |
| Secrets at rest in the UI | Only the recovery-keys surface and the masked inputs hold values |
| Recovery keys | Shown once; dropped on confirmation or lock; never broadcast |
| Thumbnails | Requested per node through `GetThumbnail`; bytes never enter global state |
| Error context | Typed fields only; the UI displays the catalog message, never provider text |
| Identifiers | Element identifiers derive from domain identifiers and stable intent, never list indexes or translated labels; the kit sidebar's index identifiers are the single recorded exception (G10) |
| Clipboard | Copying a recovery key is accepted; the surface states the exposure |
| Locking | Drops keys, child view state and cached thumbnails |

---

## 10. External crates

| Crate | Role | Source |
| --- | --- | --- |
| gpui-kit | GPUI, base behavior, components, assets | user decision Q1'; technical-spec.md 17 |
| thiserror | `ui::Error` | technical-spec.md 3.3 |
| unifs-protocol | Bus contract | workspace |
| unifs-types | Identifiers, enums, timestamp, error kind | workspace |
| gpui-kit `test-support` | UI integration tests, dev only | user decision Q1' |
| async-channel, async-broadcast | In-crate `FakeCore` over real bus endpoints, dev only | technical-spec.md 3.3 |

No `tracing`, tokio, uuid, serde, image or filesystem crate is added. Fixtures
live in-crate; the crate does not use `unifs-app` or `unifs-testkit` as a
dev-dependency (technical-spec.md 3.2).

---

## 11. Test plan

Ordered micro-features. Each begins with a failing test, is made green
minimally, then refactored with tests green. Every entry ends with formatting,
Clippy, the crate tests, the dependency-rule script and review.

| # | Name | Covers | Layers and key cases |
| --- | --- | --- | --- |
| 1 | error_message_catalog | 7 | Unit: every code maps to a fixed message; every kind fallback; unknown code and unknown kind; no message contains a code, token or provider text |
| 2 | fake_core_and_ports | 4.2, 11 | Unit and integration: `FakeCore` serves scripted commands, queries and global events through real protocol endpoints; fake identifier, dialog and clock ports; failed and cancelled picks; envelope round trip |
| 3 | boot_gate | 5.3, 6 | UI integration: NoVault with no accounts, NoVault with accounts, Locked, Unlocked, boot failure and retry; launch unlock with no event still enters the workspace; lock and unlock events switch live |
| 4 | onboarding_connect | 6.1 | UI integration: connect submits the envelope; in-flight disables; success routes to the create-or-restore choice; failure shows the catalog message |
| 5 | create_vault_and_recovery_keys | 6.2, 5.7 | UI integration: masked password and confirmation; local mismatch; encryption default; success opens keys; incomplete confirmation keeps the awaiting state; confirm submits the command and enters the workspace |
| 6 | unlock_password | 6.3 | UI integration: masked field; Enter submits; invalid password stays beside the field; success enters the workspace; unrelated failure is a full error |
| 7 | unlock_recovery_key | 6.3 | UI integration: recovery key plus new password; success opens keys; confirmation completes; failure keeps the form |
| 8 | shell_navigation | 6.4 | UI integration: five destinations; selected state; status bar; menu entries and bindings; destination actions |
| 9 | last_sync_display | 5.5 | Unit and UI: state alone before any event; “Synced <duration> ago” from the clock; a newer event replaces the duration |
| 10 | dashboard | 6.5 | UI integration: tiles from stats; per-account usage; recovery status route; encryption default; flagged rows; activity and cancel; empty and loading states |
| 11 | files_browse | 6.6 | UI integration: nil-UUID root listing; breadcrumb navigation; badges; thumbnails for image nodes and kind icons otherwise; empty and failure states |
| 12 | files_search | 6.6 | UI integration: Enter submits `Search`; results replace the table; clearing returns to the folder; failure shows the message |
| 13 | upload_flow | 6.6 | UI integration: dialog pick; empty pick is a no-op; progress; cancel sends `CancelOperation`; listing refresh on success |
| 14 | download_flow | 6.6 | UI integration: save pick; progress; completion; cancelled pick; integrity failure marks the row and shows the error |
| 15 | file_mutations | 6.6 | UI integration: new folder, rename, move with lazy folder picker, delete naming the object; core validation errors shown |
| 16 | accounts_screen | 6.7 | UI integration: list; connect more; disconnect confirm; remove confirm with consequences; reconnect |
| 17 | security_screen | 6.8 | UI integration: password change; regeneration to keys surface and confirmation; rotation warning to keys surface; pending confirmation state |
| 18 | settings_screen | 6.9 | UI integration: switch submits and reverts on failure; session information; launch mode hidden |
| 19 | global_events_and_overflow | 5.2 | Unit and UI: each global event updates its model; overflow discards tokens and re-queries; endpoint close shows the banner |
| 20 | keyboard_focus_a11y | 6.11 | UI integration: Escape dismisses and restores focus; Enter commits; F2, Delete, Ctrl+F and Ctrl+Shift+N; tab order; accessible names for icon buttons |
| 21 | secret_privacy | 6.12 | UI integration and security: canary password and recovery key never appear outside masked fields and the keys surface; locked state drops them |

Coverage: at least 85% line coverage for the crate, with full coverage on the
error catalog, boot decision, request-identifier policy, operation transitions
and secret-privacy paths.

---

## 12. Fixtures

| Asset | Location | Purpose |
| --- | --- | --- |
| `FakeCore` | crate test support | Scripted bus over real protocol endpoints, with injectable query, command and global-event replies; pumped from the test thread so GPUI's deterministic scheduler never sees a cross-thread wake |
| Fake ports | crate test support | Deterministic request identifiers, dialog selections and cancellations, clock values |
| Canary secrets | crate test support | Values that must never appear outside the allowed surfaces |
| Node and account rows | crate test support | Typed fixture builders for listings, details, accounts and operations |

No dev-dependency on `unifs-app` or `unifs-testkit` is allowed.

---

## 13. Done criteria

- Every public operation in sections 4 through 5 is implemented and reachable.
- All twenty-one micro-features were written red first, now pass, and were never
  weakened to obtain green.
- `cargo fmt --all`, `cargo clippy -p unifs-ui-gpui --all-targets -- -D warnings`,
  `cargo nextest run -p unifs-ui-gpui --all-targets`,
  `bash scripts/check-dependency-rules.sh` and `cargo deny check` pass.
- No comments, rustdoc or spec citations in code; no `unwrap`, `expect`, `panic`
  or `unsafe` outside tests; no logging dependency.
- The kit Design Guides and Coding Guides were applied: kit components before
  local composition, theme tokens before literals, stable domain element
  identifiers, retained state owned by entities, and overlays through `Root`.
- Light and dark themes were verified in review.
- No secret reaches copy, an element identifier, a tooltip, a notification or a
  test snapshot outside the allowed surfaces.

---

## 14. Known limitations and decision log

### 14.1 Known limitations

| # | Limitation | Source |
| --- | --- | --- |
| G1 | No file created or modified time is shown; the bus carries none | blueprint 17.3; protocol 5.7 |
| G2 | The flagged-files list is session-only and empty after relaunch; `GetFile` still reports a file's flag on demand | blueprint 14.1–14.2; technical-spec.md 15 |
| G3 | No vault export; there is no import path and an exported encrypted snapshot becomes unreadable after key rotation | decision Q2 #1 |
| G4 | Snapshot and backup status is limited to sync state and the last synchronized revision | decision Q2 #2 |
| G5 | There is no password-at-every-launch option; passwordless launch is the only mode | decision B20 |
| G6 | Session information has no device identifier | decision Q2 #6 |
| G7 | Envelope rollback is not detected; the UI does not claim otherwise | blueprint 22 |
| G8 | Thumbnails inflate snapshots; the first release targets modest libraries | technical-spec.md 16 item 6 |
| G9 | The launch applied log has no remembered winner names; a late winner below the local revision is detected after a snapshot-ahead rebuild | specs/unifs-app.md 10.8 |
| G10 | Kit finding (A-k rule 4): sidebar item identifiers are positional because gpui-kit 0.11.0 exposes no per-item identifier. In `gpui-component` `src/sidebar/menu.rs`, `impl SidebarItem for SidebarMenu::render` enumerates `self.items` and builds the id as `format!("{}-{}", id, ix)`; in `src/sidebar/mod.rs`, `Sidebar::render` passes the list index to the item (`group.render(ix, window, cx)`) and wraps it in `div().id(ix)`; `SidebarMenuItem` has no id setter. The fixed five-destination order keeps the identifiers stable and the UI does not use them for behavior, but they are not domain-derived: this is the exception to section 9 and B19. Re-evaluate when the kit adds a per-item identifier | kit finding, user decision A-k rule 4 |
| G11 | Configuration warnings (missing file, per-key fallback, cross-field fallback, unreadable file) are written to the process stderr by the desktop binary. No protocol message carries them, so the window cannot show them | technical-spec.md 4.5; user decision |

### 14.2 Decision log

| Topic | Decision | Source |
| --- | --- | --- |
| Kit version | Exact `gpui-kit = "=0.11.0"`, lockfile committed; upgrades are deliberate | user decision Q1'; technical-spec.md 17 |
| Kit usage | Kit component first; missing pieces composed in one local `components` module; tokens only; limitations reported | user decision A-k |
| Shell | One window, sidebar workspace with five destinations and a slim status bar; 900×600 minimum, 1200×800 default | user decision B1 |
| Menus and keys | Native menu bar with File, Edit, View, Help; bindings registered before menus; Enter, Escape, F2, Delete, Ctrl+F, Ctrl+Shift+N | user decision B2 |
| Module map | The fifteen modules in section 4.5 | user decision B3 |
| Copy | English only, in-crate, sentence case, stable intent keys; a locale seam exists but ships one locale | user decision B4 |
| UI errors | `ui::Error` only for the three port failures; bus errors displayed as received | user decision B5 |
| Ports | Identifiers, dialogs and clock only; no filesystem, browser or RNG port; search submits on Enter; no debounce timer | user decision B6 |
| Logging | None in the crate; every failure is visual | user decision B7 |
| Request identifiers | Fresh per submission; reused only for the same submission's transport retry | user decision B8; protocol 6.1 |
| Boot | `GetSessionState` plus `ListAccounts`; events are authoritative afterwards; interrupted onboarding routes to create-or-restore | user decision B9; specs/unifs-app.md 10.8 |
| Onboarding | New vault or restore after the first connected account; each path's characteristic failure routes to the other | user decision B10 |
| Move picker | Lazy `ListFolder` from the nil root | user decision B11 |
| Flagged files | Session-retained from `FileFlagged`; `GetFile` enriches; empty after relaunch | user decision B12; limitation G2 |
| Recovery surface | Dialog at first display, then a persistent awaiting-confirmation state in Security until confirmed; copyable keys | user decision B13 |
| Operations | One record per submission shown in dashboard and status bar; cancel via `CancelOperation` | user decision B14 |
| Files table | Stable columns; right-aligned sizes; real thumbnails; no timestamps or hashes | user decision B15; limitation G1 |
| Password inputs | Masked kit inputs; presence only checked locally; everything semantic stays in the core | user decision B16 |
| Fixtures | In-crate `FakeCore` and fake ports; no app or testkit dev-dependency | user decision B17; technical-spec.md 3.2 |
| Theme | Kit defaults; light and dark verified; no appearance setting in v1 | user decision B18 |
| Element identifiers | Domain-derived, never list indexes or translated labels; icon buttons carry names and tooltips; the kit sidebar's positional identifiers are the exception in G10 | user decision B19; limitation G10 |
| Password at launch | Hidden entirely in v1 | user decision B20; limitation G5 |
| Sync line | State plus “Synced <duration> ago” from the clock and the last event arrival; state alone before any event | user decision B21 |
| Vault export | Rejected for v1 | decision Q2 #1; limitation G3 |
| Thumbnails on the bus | Only as the `GetThumbnail` reply; a cached entry that cannot be read yields the absent image | decision Q4 Amendment A; protocol 9 |
| Session state query | `GetSessionState` added before UI work; launch restore implemented with it | decision Q3; specs/unifs-app.md 10.8 |
| Delete | Permanent; alert dialog names the object before the command | blueprint 22; technical-spec.md 10.6 |

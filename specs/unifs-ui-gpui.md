# unifs-ui-gpui spec  — v3 (decisions applied; execution in progress)

Status: all questions are decided. This file is now the decision record that
`specs/unifs-ui-gpui.md` will be written from, after the ordered preparatory
work lands. Execution order (user, 2026-11-28):

1. gpui-kit dependency wiring + component-map re-verification — **done,
   presented for commit approval**.
2. AGENTS.md: **unchanged**; the comment ban (no `//`, `/* */`, `///`, `//!`,
   `#[doc]`) applies as written. No document edit happens.
3. Protocol + app amendments — `GetSessionState`, launch session restore,
   `GetThumbnail` — each with its TDD micro-feature, before UI work.
4. Write `specs/unifs-ui-gpui.md`.

---

## A. Fixed by the documents (not up for discussion)

| Item | Source |
| --- | --- |
| Crate row: GPUI user interface; depends on **protocol + types only** (plus the approved external `gpui-kit` and `thiserror`) | technical-spec 3.1, 3.3 |
| Only `unifs-desktop` depends on the UI; UI never sees an engine type | technical-spec 3.2 rules 1–2; specs/unifs-app.md 1.1 |
| GPUI is the framework; GPUI keeps its own executor; bus channels are runtime-agnostic; nothing tokio crosses | technical-spec 2 (UI row), 4.6 |
| GPUI/kit upgrades are deliberate, exact-pin, lockfile committed | technical-spec 17; user decision Q1' |
| Bus surface: 18 commands, 8 queries (+2 amended: `GetSessionState`, `GetThumbnail`), per-request events, 7 global events, `CoreHandle` (3 endpoints), `SecretString`, `ErrorDto`, version 1, catalog lock | technical-spec 5.1–5.3; specs/unifs-protocol.md 4, 5, 7; amendments below |
| Screens required: dashboard, accounts, files, settings & security, vault management | blueprint 17.1–17.5, 18 |
| Recovery keys shown once with mandatory saved-confirmation before old copies are deleted | blueprint 4.7 step 3, 17.4 |
| Delete is permanent; the interface asks for confirmation; confirmation copy names the object | blueprint 22; technical-spec 10.6 |
| Errors travel as code/kind/context; the UI maps code → localized message with generic fallback for unknown codes; no raw provider text | technical-spec 4.3; specs/unifs-protocol.md 7.3 |
| File dialogs sit behind an injected adapter (OS-specific part) | technical-spec 13, 4.1 |
| Time/randomness injected; decision logic pure; **no comments or Rust-specific documentation in code** (no `//`, `/* */`, `///`, `//!`, `#[doc]`); no spec citations in code; no `unwrap`/`expect`/`panic` outside tests; no `unsafe` | technical-spec 4.1; AGENTS.md spec rules (ban stands as written, user 2026-11-28) |
| Progress coalescing owned by the core; secrets never on the global broadcast | technical-spec 4.5, 16 item 9 |
| Root folder addressed by the nil UUID | specs/unifs-app.md decision log; protocol 5.5 |
| Flagged files surface only those found at upload or access time | blueprint 14.1–14.2; technical-spec 15 amendment to 17.1 |
| TDD, all layers, ~85% coverage floor, three-OS CI, dependency-rule script | technical-spec 14; AGENTS.md |
| Phase 8 order: protocol headless tests first (done), then GPUI screens, desktop last | technical-spec 17 |
| The gpui-kit Design Guides and Coding Guides are normative for this crate | user-provided skills; gpui-kit AGENTS.md |
| Desktop composition root passes the handle to the UI; UI talks to the core only through the bus | technical-spec 3.1, 3.2 |

### A-k. gpui-kit usage (normative)

1. gpui-kit is the component and style system for this crate. Use a kit
   component wherever one exists; no local replacements.
2. Missing components are composed from kit primitives in a single local
   `components` module. Never fork, copy, or patch kit source.
3. Style only through kit tokens: no raw colors, sizes, spacing, radii, or
   font values in screen code. (The coding guides' audited exceptions —
   one-device-pixel hairlines, platform window insets, raster dimensions —
   remain the only documented escape, and each is reported.)
4. Any kit limitation that forces a workaround is reported as a finding, not
   hidden.
5. Verify every builder signature against the published crate's source in the
   cargo registry for the pinned version (or its docs.rs page), never against
   the git main branch or memory.

### A2. Component map (verified against published 0.11.0 source)

Every row was re-verified against `gpui-kit 0.11.0` / `gpui-component 0.11.0`
/ `gpui-base 0.11.0` / `gpui-pre 0.3.14` as extracted from the cargo registry.
Rows marked ⨯ differ from the v2 map (which was drafted from the deleted
git-main clone).

| Screen element | Kit component / composition (published 0.11.0) |
| --- | --- |
| Window root, overlay layers | `gpui_kit::open_window` + gpui-base `Root` (layers mount automatically) |
| Title bar | `component::title_bar::TitleBar` |
| Sidebar navigation | `component::sidebar::Sidebar<E: SidebarItem>` (generic; `menu`, `group`, `footer`, `header` submodules) |
| Status bar | `component::status_bar::StatusBar` |
| Files table | `component::table::{DataTable<D: TableDelegate>, TableState, TableDelegate}` (generic over the delegate) |
| Badges (protection, split, status) | `component::badge::Badge` |
| Breadcrumb | `component::breadcrumb::{Breadcrumb, BreadcrumbItem}` |
| Confirm dialogs | `WindowExt::open_alert_dialog` (`component::dialog::alert_dialog`) |
| Input dialogs | `WindowExt::open_dialog` (`component::dialog::dialog`) + `component::form::{Form, Field}` |
| Move dialog (folder picker) | kit `Dialog` + `component::tree::Tree` — ⨯ `TreeState`, `TreeItem`, `TreeEntry` are re-exported from **gpui-base** (`component::tree` re-exports them); constructor is `tree(state, render_item)` |
| Recovery-keys surface | composed locally: kit `Dialog` shell + rows of `component::clipboard::Clipboard` (copy) + `component::button::Button` (confirm) + `component::alert::Alert` (one-time-display warning) |
| Masked inputs | `component::input::{Input, InputState}` with `InputContentType::Password` (`component::input::content_type`; maps to accessibility `Role::PasswordInput`) |
| Search field | `component::input::{Input, InputState}` |
| Encryption-default toggle | `component::switch::Switch` |
| Activity list (dashboard) | — ⨯ `VirtualList`, `v_virtual_list`, `h_virtual_list` live in **gpui-base** (re-exported via `component::virtual_list`); rows composed locally |
| Progress | `component::progress::{Progress, ProgressCircle}` + `component::spinner::Spinner` |
| Error display | `component::alert::Alert` inline + `WindowExt::push_notification` (`component::notification::Notification`) for asynchronous failures |
| File thumbnails | `img` via `gpui_kit::*` (`pub use ::gpui::*`) with a byte source |
| Empty states | — ⨯ upgraded: kit `component::empty::Empty` (+ `EmptyHeader`, `EmptyMedia`) exists in 0.11.0; no local composition needed |
| Menu bar | — ⨯ confirmed finding (A-k rule 4): the kit ships `native_menu::NativeMenu` (a positional popup menu), **not** a menu-bar wrapper; the menu bar is composed locally via GPUI `set_menus` (present in `gpui-pre 0.3.14`, including its test-platform stub) |
| Icons | `component::icon::{Icon, IconName}`; icon-only buttons carry labels/tooltips |

Kit umbrella surface confirmed for the pinned version: `application`,
`init(cx)`, `open_window`, `component`, `base`, `assets`, `platform`,
`gpui::*` at the root, and the `test` module (`TestWindowExt`, `TestEventExt`,
`TestInput`, `TestQueryExt`, `TestSupportExt`, `ElementSnapshot`,
`ClickOptions`) gated by the `test-support` dev-dependency feature.

## B. Decided by me (kept per your instruction)

1. **Shell:** one window; sidebar workspace with five destinations (Dashboard, Files, Accounts, Security, Settings) + slim status bar; minimum window 900×600, default 1200×800.
2. **Native menu bar** (File/Edit/View/Help) mirroring one command set; keybindings bound before menus; keys: Enter commits dialogs, Escape dismisses topmost, F2 rename, Delete delete, Ctrl+F search, Ctrl+Shift+N new folder.
3. **Module map:** `catalog`, `ports`, `components`, `shell`, `boot`, `onboarding`, `unlock`, `recovery_keys`, `dashboard`, `files`, `accounts`, `security`, `settings`, `operations`, `state`.
4. **English-only copy catalog** in-crate, sentence case, keyed by stable intent; a locale seam exists but ships one locale.
5. **`ui::Error`** only for port failures (`ui.dialogs.failed`, `ui.clock.failed`, `ui.identifiers.exhausted`; kinds Transient/Bug); bus errors display as received, never re-wrapped.
6. **Ports:** `IdentifierSource` (fresh request IDs), `FileDialogs` (pick open files, pick save path) and `Clock` (now-milliseconds; time-since-last-sync display) — no filesystem, browser, or RNG port; `unifs-desktop` owns the adapters. Search submits on Enter; the Clock port introduces no debounce timers.
7. **No logging in the crate** (no `tracing` dependency); all failures surface visually.
8. **Request IDs:** fresh per logical submission; reused only for a transport retry (bus full) of that same submission, per protocol 6.1.
9. **Boot:** one `GetSessionState` query plus `ListAccounts` decides the boot surface; `VaultUnlocked`/`VaultLocked` events are authoritative afterwards. `NoVault` + accounts present routes to create-vs-restore (interrupted onboarding), never to the unlock gate.
10. **Onboarding** asks "new vault" vs "restore" after the first `AccountConnected`; each path's characteristic error routes the user to the other one.
11. **Move dialog** uses a folder picker lazy-loading `ListFolder` from the nil-UUID root.
12. **Flagged files** are session-retained from `FileFlagged` events on the dashboard; `GetFile` enriches the reason. Known limitation G2: the list is empty after relaunch.
13. **Recovery-keys surface:** dialog at first display, then a persistent "awaiting confirmation" state in Security until `ConfirmRecoveryKeysSaved`; keys copyable; clipboard exposure documented as accepted.
14. **Operations model:** one UI record per submission (id, kind, state, last progress) shown in dashboard activity + status bar; cancel via `CancelOperation`.
15. **Files table:** stable columns (thumbnail-or-kind-icon, name, size, protection badge, split badge, integrity indicator); right-aligned numbers; real thumbnails via `GetThumbnail`; no timestamps or hashes shown (known limitation G1).
16. **Password/recovery inputs** are masked kit inputs; the UI checks presence only — all semantic validation stays in the core, never duplicated.
17. **Fixtures in-crate:** `FakeCore` (scripted bus over real protocol endpoints), fake ports (identifier source, dialogs, clock), canary secrets — no dev-dependency on `unifs-app`/`unifs-testkit` (forbidden by 3.2).
18. **Theme:** kit defaults, light + dark both verified in review; no appearance setting in v1.
19. **ElementIds** are domain-derived (e.g. delete + node id), never list indexes or translated labels; icon-only buttons carry labels/tooltips.
20. **Password-at-every-launch:** hidden entirely in v1 (no read-only display).
21. **Status bar sync line:** sync state plus "Synced <duration> ago" computed from the Clock port and the arrival time of the last `SyncStateChanged`; before any event it shows the state alone.

## C. Final decisions and reports

### Q1' — gpui-kit dependency: RESOLVED (crates.io, exact pin)

- **Pinned version: `gpui-kit = "=0.11.0"`** (latest published, 2026-11-23,
  Apache-2.0, not yanked). Resolved tree: `gpui-component 0.11.0`,
  `gpui-base 0.11.0`, `gpui-kit-assets 0.11.0`, `gpui-pre 0.3.14` (with
  `gpui-pre-linux/platform/windows/apple…` snapshots), `gpui-fast 0.1.19`
  (optional backend, not enabled).
- No workspace addition, no path or git dependency, no `.gitmodules`, no
  workspace `exclude` entry. The local clone is deleted and stays deleted.
- Wiring performed (presented for commit): `crates/unifs-ui-gpui/Cargo.toml`
  gains `gpui-kit = "=0.11.0"` and a dev-dependency
  `gpui-kit = { version = "=0.11.0", features = ["test-support"] }`;
  `Cargo.lock` regenerated (912 new package entries); `cargo check -p
  unifs-ui-gpui` passes (46.5 s, Linux native stack present).
- `deny.toml` license allow-list extended with the kit tree's licenses:
  **MPL-2.0** (cbindgen, dwrote via gpui-pre-platform), **0BSD**
  (enum-iterator + derive via gpui-component), **NCSA** (libfuzzer-sys via
  rav1e ← image ← gpui-base/gpui-pre), **CC0-1.0** (notify, tiny-keccak,
  const-random-macro via zed-xim ← gpui-pre-linux). `cargo deny check` now
  fully green (advisories, bans, licenses, sources). Duplicate-version
  warnings (windows-sys etc.) remain warnings under the existing policy.
- Upgrades are a deliberate version bump plus lockfile update.

### Q2 — split resolutions (all final)

| # | Blueprint item | Resolution |
| --- | --- |
| 1 | 17.5 vault "export" | **Rejected for v1 — known limitation.** Reasons (user): there is no import/restore path, so an export cannot be used; and an exported encrypted snapshot becomes unreadable after Vault Key rotation (rotation deletes old-key objects and the envelope drops the old key). No `ExportVault` command, no export UI. |
| 2 | 17.5 snapshots/backup status | Known limitation: sync state + last synced revision only |
| 3 | 17.5 "last synchronization" | Resolved: Clock port (B6, B21) |
| 4 | 17.3 file-browser thumbnails | **Approved — Amendment A** (below) |
| 5 | 17.4 password-at-every-launch | Hidden entirely in v1 (B20) |
| 6 | 17.4 device identifier | Known limitation: session info without device id |

Additional reported gaps (known limitations; future additive fixes exist but
are not proposed):

- **G1 — no file timestamps:** `NodeSummary`/`FileDetail` carry no created or
  modified fields; the file table shows no modified date.
- **G2 — flagged files are session-only:** the dashboard list is empty after
  relaunch (`GetFile` still reports per-file flag state on demand).

### Q3 — RESOLVED (c): launch session restore + session-state query

Verified in `crates/unifs-app/src`: `CoreState::new` restores OAuth providers
but leaves `session: None`, `key_blob: None` (and deletes the stored key blob
when `password_at_launch` is set); the session is established only by
`CreateVault` and `UnlockVault` (the only two `state.session = Some(...)`
sites); `VaultUnlocked` is broadcast only inside those flows. Same-device
relaunch today is always password-gated; blueprint 4.3's passwordless relaunch
is neither specified nor implemented.

Amendments to land (TDD micro-features, before UI work):

1. **specs/unifs-protocol.md:** add query `GetSessionState` (no fields) with
   result `SessionStateReport { state: SessionState }`, `SessionState =
   NoVault | Locked | Unlocked`. Served from local state, no network, answers
   regardless of lock state. Query count 8 → 9; catalog fixture updated as one
   explicit, reviewed change (pre-release, version stays 1).
2. **specs/unifs-app.md:** new subsection "Launch session restore": at core
   build, when the database records a vault, the credstore holds the key blob,
   and password-at-launch is off, the core rebuilds the unlocked session from
   the local projection without a password and without network access, and
   broadcasts `VaultUnlocked`; missing blob, unavailable credstore, or failed
   rebuild leaves the session locked; the launch `VaultUnlocked` may be
   broadcast before any UI subscribes, so bus consumers read `GetSessionState`
   at boot instead of inferring from events; the sync task reconciles with the
   cloud once polling runs. Plus a `GetSessionState` row in the query-dispatch
   table and decision-log rows.
3. **TDD code changes** in `unifs-protocol` and `unifs-app` land as their own
   micro-features, committed before UI work begins.

### Q4 — Amendment A approved; Amendment B rejected

**Amendment A — `GetThumbnail` (approved as written):**

- Query `GetThumbnail { node_id }` → result `Thumbnail { node_id, image:
  optional byte string }` — the same JPEG the vault stores (≤ 8192 bytes,
  long edge ≤ 160 px; specs/unifs-media.md 4.6; technical-spec 16 item 6).
- Served by the app from the local thumbnail cache (db `thumb_ref` + cache
  directory) through its injected `LocalFiles` port — no network.
- specs/unifs-protocol.md §9 becomes: thumbnail bytes cross the bus **only**
  as the reply to `GetThumbnail`; never on `NodeSummary`, global events, or
  error context.
- Errors reuse `app.node.not_found`, `app.node.not_file`.
- UI effect: files table shows real thumbnails for image nodes (B15);
  `FakeCore` serves scripted JPEG bytes; rendering via kit `img`.

**Amendment B — `ExportVault` (rejected):** see Q2 #1. No command, no UI.

## D. Test plan (ordered micro-features — final, 21 entries)

| # | Name | Covers |
| --- | --- | --- |
| 1 | error_message_catalog | Every protocol/app code → fixed English message; kind fallbacks; unknown-code fallback (unit) |
| 2 | fake_core_and_ports | `FakeCore` scripted over real protocol endpoints; fake `IdentifierSource`/`FileDialogs`/`Clock`; envelope round-trip |
| 3 | boot_gate | `GetSessionState`: NoVault + no accounts → onboarding welcome; NoVault + accounts → create-vs-restore (interrupted onboarding, never the unlock gate); Locked → unlock gate; Unlocked → workspace; lock/unlock events switch live states; eventless unlocked boot still lands in the workspace |
| 4 | onboarding_connect | Connect button → `ConnectAccount` envelope; in-flight disabled state; result → create-vs-restore choice |
| 5 | create_vault_and_recovery_keys | Password+confirm, encryption default; `CreateVault`; result keys → keys surface; confirm → `ConfirmRecoveryKeysSaved`; unconfirmed stays pending |
| 6 | unlock_password | Masked field, `UnlockVault`, wrong-password message near field, `VaultUnlocked` → workspace |
| 7 | unlock_recovery_key | Recovery path with new password; `UnlockWithRecoveryKey`; result keys → keys surface → confirm |
| 8 | shell_navigation | Sidebar destinations, selection state, status bar, menu bar, destination actions |
| 9 | last_sync_display | Clock port: status bar shows "Synced <duration> ago" from the last `SyncStateChanged`; state-only before any event |
| 10 | dashboard | Stats, per-account usage, recovery status, encryption default, activity list, empty/loading states |
| 11 | files_browse | Root listing from nil UUID, breadcrumb, navigation, per-file badges, empty/loading; real thumbnails for image nodes via `GetThumbnail`, kind icons otherwise |
| 12 | files_search | Enter-submitted `Search`, results view, clearing back to folder view |
| 13 | upload_flow | Dialogs port → `UploadFiles`; progress; cancel; listing refresh |
| 14 | download_flow | Destination picker → `DownloadFile`; progress; completion; integrity failure flags the row and shows the error |
| 15 | file_mutations | New folder, rename, move (folder picker), delete confirmation naming the object; core validation errors shown |
| 16 | accounts_screen | List, connect more, disconnect confirm, remove confirm with consequences, reconnect |
| 17 | security_screen | Password change; regenerate → keys surface → confirm; rotation with warning → keys surface → confirm |
| 18 | settings_screen | Encryption default switch → `SetEncryptionDefault`; session info (vault id, revisions, unlock method); launch mode hidden in v1 |
| 19 | global_events_and_overflow | Sync state, account status, `FileFlagged`, `OperationProgress` handling; overflow error → full re-query |
| 20 | keyboard_focus_a11y | Escape dismiss + focus restore, Enter commit, F2/Delete/Ctrl+F, tab order, accessible names for icon buttons |
| 21 | secret_privacy | Canary password/recovery key never rendered outside the masked field and the keys surface; masked values never exposed |

---

Nothing is committed yet. The wiring diff is ready for review:
`crates/unifs-ui-gpui/Cargo.toml`, `Cargo.lock`, `deny.toml`, and this
proposal file — proposed as one commit, `chore: pin gpui-kit 0.11.0 for the
ui crate`. After that commit lands, the protocol + app amendments begin as
their own micro-features, then `specs/unifs-ui-gpui.md` is written.

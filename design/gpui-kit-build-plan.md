# Unifs GPUI Kit implementation plan

## 1. Purpose and scope

Build the active Terrazzo desktop design in `crates/ui-gpui` using the pinned `gpui-kit = "=0.11.0"` facade. Keep `crates/desktop` as the composition root and preserve the existing protocol, domain, persistence, crypto, and provider boundaries.

This is a full UI implementation plan, not a visual reskin. The target is the 67-frame design in `design/unifs-desktop.figcraft`, with behavior defined by the current Rust code and tests. Reference-only frames are not product screens.

### Source of truth

1. User decisions in this session.
2. Tests and current Rust behavior.
3. Code, protocol types, error codes, and `scripts/check-dependency-rules.sh`.
4. The Terrazzo design package under `design/`.
5. Historical design at git tag `specs-final`.

If design and code disagree, stop and report the conflict. Do not silently restore old behavior or invent a backend capability.

### Reviewed baseline

This revision was re-verified against repository `936f3c55e43344fd9f67ecdb4aa8ff6b2575dd6f` (still `HEAD`; no newer commit on any local or remote ref, so the baseline hash is unchanged) and pinned local sources for `gpui-kit 0.11.0`, `gpui-component/gpui-base 0.11.0`, and `gpui-pre 0.3.14`. Every code claim below was checked against that commit; conflicts are recorded in §2 instead of resolved by guesswork. Each work unit must re-run the citation check (§16 rule) before it starts.

---

## 2. Decisions recorded for this plan

| Decision | Plan |
| --- | --- |
| Recovery handoff after vault creation | Acknowledgment only. Show/copy the five keys and close with `Done`. Do not send `ConfirmRecoveryKeysSaved`. With W0h, the new set is marked unacknowledged until `Done`. |
| Recovery handoff after vault-key rotation | Acknowledgment only. Old copies were already pruned and the new set is already uploaded before keys are returned. Do not send `ConfirmRecoveryKeysSaved`. With W0h, the new set is marked unacknowledged until `Done`. |
| Recovery regeneration and recovery unlock | Keep the real confirmation gate. A pending `RecoverySetReplacement` journal exists and accepts `ConfirmRecoveryKeysSaved`. |
| Recovery handoff lifecycle | **W0h is an approved parallel lane** (§7 W0h): restart rolls back a pending replacement, the acknowledged flag is local per-device, and there is no resume command. W0a, W6b and W7 stay gated on its implementation, not on a new decision. |
| Unacknowledged recovery set (create/rotate) | **Approved:** a local per-device flag, persisted before the first destructive step (prune/upload), cleared only on `Done` or successful regeneration. No resume command; the remedy is Regenerate. Status bar and Security distinguish "copies present" from "user acknowledged keys". Fault-injection test covers a crash between prune and upload. See §7 W0h. |
| Pending confirmation after restart | **Approved policy:** roll back — discard the newly uploaded copies and keep the old set valid. Applies to `RecoverySetReplacement` journals; rotation has no rollback API (conflict in §2.1). Document that after recovery unlock the used key stays valid until confirmation of the new set. |
| ChangePassword late failure | **Approved for v1: copy only** — "try your new password first, then your old one." No backend state and no error-code change in v1. Distinct pre-/post-publish codes are a future option only (§7 W0h, §2.2). |
| Key material cleanup in the UI | `types` has no secret wrapper; `protocol::SecretString` (`zeroize::Zeroizing<String>`) and `RecoveryKeySet` do, and `ui-gpui` already stores `RecoveryKeys` in that wrapper. `ui-gpui` has no `zeroize` dependency, so downstream UI copies are **dropped, not zeroized** (§4.5). |
| Clipboard policy | **Approved:** warning copy only; accept OS-controlled clipboard lifetime; no timed clear. The pinned `component::clipboard::Clipboard` has no clear API (§4.5). |
| Backend failure communication | Use `RequestEvent::Failed(ErrorDto)`. Transport-stream closure means **outcome unknown**, not a definite failure. Retry only under a command-specific policy and always use a new request ID for a user-level rerun. |
| Typography | Bundle static instances of Syne, Onest, and JetBrains Mono at the required weights, with OFL licenses and checksums. Do not rely on system fonts or on variable-weight selection in the pinned text backends. |
| Dark theme | Implement and test semantic dark tokens, but do not add a product appearance toggle. Frame 53 is a reference proof. Maintaining and testing dark tokens without a user-visible toggle is **confirmed accepted by the user**; recorded in the risk register (§15), not an open decision. |
| Citation freshness | Each work unit re-verifies every `file:line` citation it relies on against the current commit before starting (§16). Line numbers in this plan are a snapshot, not a contract. |
| Window | Default 1280×800; minimum 1024×700. |
| Dependencies | No new crate or package dependency. Fonts are binary assets. |
| UI isolation | `ui-gpui` continues to depend only on `protocol`, `types`, `gpui-kit`, and `thiserror`. |
| State isolation | Backend state, UI state, and component state have separate authoritative owners. Feature controllers and the intent registry get explicit owners and files. |
| Theme/layout swapping | Theme and layout are independent modules with stable token contracts; feature views do not depend on a concrete Terrazzo implementation. |
| Master removal | Preserve the backend-supported command and expose it through the bus with explicit high-risk copy. No UI-only block. Backend target-content verification is a separate release gate. |
| Pane geometry | `ResizableState` is the sole owner of live pane sizes. `LayoutTokens` owns defaults/constraints; `UiState` owns the selected profile. |
| Sidebar width | Kit `Sidebar` owns collapse width for v1. Do not make the sidebar a drag-resizable panel at the same time. |
| Activity | Load authoritative `OperationList` through `GetOperations`; the local UI registry is only diagnostic context keyed by `RequestId`. |

### Contract disagreement resolved for planning

The current UI always submits `ConfirmRecoveryKeysSaved` from the shared recovery dialog (`crates/ui-gpui/src/shell/boot_flow.rs:249–310`). Fresh creation and rotation populate the same dialog state (`crates/ui-gpui/src/shell/commands.rs:119–146,312–321`), but the backend accepts confirmation only when a `RecoverySetReplacement` journal exists (`crates/app/src/vault_recovery.rs:233–245`). Fresh creation returns keys without that journal (`crates/app/src/vault_create.rs:331–353`), and rotation finishes its journal before returning keys (`crates/app/src/vault_rotation.rs:392–420`).

Use two explicit handoff types:

- `RecoveryConfirmation`: recovery unlock and regeneration; sends `ConfirmRecoveryKeysSaved`.
- `RecoveryAcknowledgment`: vault creation and rotation; closes only with `Done`.

Never claim atomic old-key invalidation. Confirmation deletes previous lookup IDs sequentially and can be partial on failure (`crates/app/src/vault_recovery.rs:247–275`).

**Additional verified facts that W0h addresses (now approved; §7 W0h):**

- Rotation prunes stale recovery objects at `crates/app/src/vault_rotation.rs:368`, deletes resume lookups at `:372`, uploads the new set at `:390`, persists lookups at `:393`, finishes the journal at `:400`, and only then returns the keys at `:416`. Fresh creation returns keys from `crates/app/src/vault_create.rs:331–353`. Verified: `RecoveryStatusReport` carries only `copies_present` (`crates/protocol/src/dto.rs:107–108`) and `SessionState` has no acknowledgment field. If the app dies between upload and `Done`, old keys are already dead and nobody has seen the new ones. There is no bus-visible acknowledgment state; the approved remedy is a local per-device flag (§7 W0h).
- `ChangePassword` publishes the new envelope at `crates/app/src/vault_recovery.rs:131`, then has fallible steps at `:143` (`delete_envelopes_except`), `:147` (`save_keys`), `:148` (`update_sync_state`) and `:157` (`finish_key_journal`) before returning success at `:163`. A failure after publication leaves both passwords plausibly valid. `UnifsApp::resume_password_change` and `rollback_recovery_replacement` (`crates/app/src/builder/app.rs:35,53`) are direct APIs, **not** bus commands; neither covers `VaultKeyRotation` or fresh creation.
- Envelope publication is **not a single atomic step**: `publish_envelope` uploads the object, re-lists envelopes, selects the winner, and deletes the upload on conflict (`crates/app/src/objects.rs:163–177`). A failure can therefore occur between upload and selection, so there is no clean atomic boundary on which to base distinct pre-publish/post-publish error codes today. The change-password ambiguity from the review remains real for fallible steps after `publish_envelope` returns `Ok` (`crates/app/src/vault_recovery.rs:143,147,148,157`).
- Boot/session bug from review item 3 is **already fixed** on this baseline and the assertion is exact: `crates/desktop/src/tests.rs:206` `a_relaunched_local_connect_keeps_the_interrupted_onboarding_surface` asserts `BootSurface::InterruptedOnboarding` both immediately after connect and after relaunch (and a duplicate connect fails with `app.account.exists`). `decide` returns `InterruptedOnboarding` only for `(NoVault, Some(non-empty accounts))` (`crates/ui-gpui/src/boot.rs:17–25`), so a welcome screen (`FirstUse`, "Welcome to Unifs") would fail the assertion. That surface renders "Finish setting up your vault" and calls `render_boot_accounts`, which emits one `boot-account-{AccountId}` row per connected account (`crates/ui-gpui/src/shell/boot_render.rs:68–92`, `:5–35`). The test passes on `HEAD`; UI coverage is in `crates/ui-gpui/src/shell/tests/boot.rs:384–422`, and `crates/ui-gpui/src/shell/commands.rs:111–114` re-runs boot on `AccountConnected`. **No W0 unit is needed** — the test proves the app is past the welcome screen with the account listed.

Conflicts between these findings and code are listed in §2.1 and are not silently resolved here.

### 2.1 Conflicts and corrections found during this revision

| Finding vs code | Resolution |
| --- | --- |
| Report said "types provides a secret wrapper?" | `types` has none (only a redacted `Debug` for `AccountRecord::display_identifier` at `crates/types/src/records/account.rs:29`); `protocol` does. The plan now names `protocol::SecretString`/`RecoveryKeySet` and does not claim UI-wide zeroization. |
| Report implied boot/session bug unfixed | Fixed; see the passing test cited above. The plan does not add a W0 unit for it. |
| §3.1 previously said `run(startup, ports)` | Real signature is `run(core: CoreHandle, ports: UiPorts)` at `crates/ui-gpui/src/lib.rs:25`; §3.1 now matches W1d. |
| W0h previously scoped only to `RecoverySetReplacement` regeneration/recovery unlock | Rotation and creation have no pending journal or rollback API; the approved local acknowledged flag covers them instead of reusing the confirmation journal, and rotation rollback is explicitly out of scope. |
| Report asked to "document auto-clear only if GPUI/gpui-kit can do it reliably" | `component::clipboard::Clipboard` (`gpui-component-0.11.0/src/clipboard.rs:14–170`) writes a `SharedString` to the system clipboard and has no clear API; no reliable auto-clear is claimed. User confirmed: warning copy only, OS lifetime accepted, no timed clear. |
| Approved rollback policy vs rotation code | Approved policy is "discard new copies, keep the old set valid." This works for `RecoverySetReplacement` (`rollback_recovery_replacement` deletes new lookups and marks the journal failed; `recovery_lookups` changes only at confirmation, `crates/app/src/vault_recovery.rs:257`). It does **not** work for `VaultKeyRotation`, which has no rollback API and updates `set_recovery_lookups` at upload time (`crates/app/src/vault_rotation.rs:393`). W0h must not claim rotation rollback; the local acknowledged flag + Regenerate is its remedy. |
| Proposal for distinct ChangePassword error codes vs atomicity premise | `publish_envelope` is multi-step (`crates/app/src/objects.rs:163–177`), not atomic. Distinct codes are deferred pending an atomic publish point and explicit error-code approval; v1 is copy-only. |
| Boot finding vs exact assertion | `InterruptedOnboarding` is not a vague "onboarding surface": it requires a non-empty account list and renders the account rows; welcome is `FirstUse`. Test passes on `HEAD`; no W0 unit added. |

### 2.2 Approval status and remaining decisions

Already approved (recorded, not open):

- **W0h as a parallel lane**, with the rollback policy for pending confirmation after restart, the local per-device acknowledged flag (persist before prune/upload, clear on `Done` or successful regeneration, no resume command, remedy Regenerate), and the fault-injection test covering a crash between prune and upload.
- **ChangePassword v1 copy only**: "try your new password first, then your old one." No backend state and no error-code change.
- **Clipboard**: warning copy only, OS clipboard lifetime accepted, no timed clear.
- **Dark tokens** without a user-visible toggle: accepted maintenance cost (§15).
- **W0h timing**: parallel decision, first manual milestone independent of it (§16).

Still requiring explicit approval before any change:

1. **New error codes for ChangePassword** (future, not v1): distinct pre-publish vs post-publish outcomes would require making `publish_envelope` a single atomic commit point first. No error-code change may be made until that backend work and the codes are approved.
2. **Rotation rollback** is not achievable with current code (§2.1); do not claim it. If the user wants rotation rollback, that is a separate backend decision with its own state and migration.
3. **Local acknowledged-flag persistence location**: `ui-gpui` has no filesystem access, so the flag must be persisted through an injected `UiPorts` port or an additive local store owned by `desktop`/`app`. It must not change SQLite schema, vault CBOR, key envelope, or encrypted file formats without a separate approval.

---

## 3. Current architecture map

### 3.1 Composition and lifetime

```text
desktop::main
  ├─ logging, runtime profile, config.toml, data/cache paths
  ├─ app::UnifsAppBuilder
  │    └─ UnifsApp
  │         ├─ Tokio runtime
  │         ├─ SQLite/QueryContext
  │         ├─ provider + credential store
  │         ├─ command/query/global-event bus
  │         └─ dispatch + sync tasks
  ├─ UiPorts
  └─ ui_gpui::run(core, ports)
       └─ GPUI Application
            └─ Window(s)
                 └─ gpui-kit Root
                      └─ Workspace / fatal surface
```

Evidence:

- Desktop constructs the core and UI ports at `crates/desktop/src/main.rs:102–160`.
- UI bootstrap is `pub fn run(core: CoreHandle, ports: UiPorts)` at `crates/ui-gpui/src/lib.rs:25`; current window defaults are 1200×800 / minimum 900×600 at `:31–41` (W1d changes these to 1280×800 / 1024×700).
- `Workspace::new` owns retained UI state at `crates/ui-gpui/src/shell/mod.rs:107–181`.
- Core shutdown aborts service/sync tasks (`crates/app/src/builder/app.rs:128–141`).

### 3.2 Current correctness gaps (tracked backlog, not a pre-migration gate)

1. `Workspace::render` clears inputs, opens dialogs, and moves focus (`crates/ui-gpui/src/shell/mod.rs:270–297`).
2. Folder/search/move replies have no generation or identity (`crates/ui-gpui/src/shell/files_view.rs:20–101`; `crates/ui-gpui/src/shell/mutations.rs:166–210`).
3. Event-stream closure is treated as retryable even though `CoreHandle` owns one receiver (`crates/ui-gpui/src/shell/events.rs:15–31`; `crates/ui-gpui/src/shell/transfers.rs:262–275`).
4. Root actions are not gated by boot surface or overlays (`crates/ui-gpui/src/shell/mod.rs:334–370`).
5. Selection is index-based (`crates/ui-gpui/src/files.rs:30`; `crates/ui-gpui/src/shell/accounts_view.rs:121–165`).
6. Flag visuals and accessibility labels can disagree (`crates/ui-gpui/src/files.rs:158–194`).
7. Failed flag-detail lookup fabricates `ProviderChecksumMismatch` (`crates/ui-gpui/src/shell/transfers.rs:247–255`).
8. Cancellation is offered for every active operation (`crates/ui-gpui/src/shell/dashboard_view.rs:168–176`).
9. Files loading has no normal retry path (`crates/ui-gpui/src/shell/files_view.rs:5–18`).
10. Search hard-codes 200 instead of the protocol default (`crates/ui-gpui/src/shell/files_view.rs:62`).
11. Tasks/subscriptions accumulate (`crates/ui-gpui/src/shell/mod.rs:102–104`; `crates/ui-gpui/src/shell/mutations.rs:24–29`).
12. `Restore existing data` and `About Unifs` are inert (`crates/ui-gpui/src/shell/boot_render.rs:86`; `crates/ui-gpui/src/shell/mod.rs:340–342`).
13. Activity uses only local command records; `GetOperations` is never queried.
14. Request results route to the currently displayed form, not the form that submitted them.
15. `Quit` bypasses window-close policy, and Linux title-bar close is unwired.

These are separate correctness work units. Do not hide them inside the visual redesign. **Correction to the earlier claim that all 15 are fixed before visual migration:** they are not. The first manual milestone (§16) ships before this backlog is closed. Owners are:

| Gap | Work unit |
| --- | --- |
| 1, 4, 14 | W0b (render purity, action gating, stale form results) |
| 2, 11 | W0d (generation/identity, task pruning) |
| 3 | W0c (stream closure) |
| 5, 6, 7 | W0e (stable identity, flag honesty) |
| 8, 9, 10, 12 | W0f/W0g (cancellation, retry, search limit, inert commands) |
| 13 | W9 (authoritative `GetOperations`) |
| 15 | W2a (unified close/quit policy) |

The boot/session symptom reported as "Google connect succeeds but the app stays on the welcome page, including after relaunch" is **already fixed** on this baseline (see §2 evidence: `crates/desktop/src/tests.rs:206` passes on `HEAD`). It is not a W0 unit; the cited tests are retained as regression protection.

---

## 4. Target architecture

### 4.1 Crate boundaries

```text
desktop
  ├─ app
  ├─ ui-gpui
  │    ├─ protocol
  │    ├─ types
  │    ├─ gpui-kit =0.11.0
  │    └─ thiserror
  └─ platform adapters
```

`ui-gpui` must not import `app`, provider implementations, SQLite, crypto, vault, storage, OAuth, or credential-store types. Desktop passes neutral `EnvironmentInfo` through `UiPorts`. Protocol remains an already-approved UI dependency.

### 4.2 Three-layer state isolation

| Layer | Authoritative owner | Examples | Rule |
| --- | --- | --- | --- |
| Backend state | `app`/core | Session, vault, accounts, files, settings, operations, sync, recovery status | UI receives DTOs/events and sends commands. It never becomes the source of truth. |
| UI state | Root-owned `UiState` entity | Theme mode, layout profile, active destination, origin/return context, window layout preference | Presentation memory only. Backend snapshots are disposable render projections. |
| Component state | Narrow component/entity owner | `SidebarState` value, `InputState`, `SelectState`, `TableState`, `ListState`, form drafts, overlay workflow intent | Local lifecycle only. Kit Root owns overlay stacking/focus restoration. |

Key boundaries:

- `SidebarState` is an application-owned plain value controlling kit `Sidebar::collapsed(bool)`; it is not a nonexistent kit type.
- `UiState` owns theme mode, layout profile, active destination, and navigation origin. It does not own live pane sizes.
- `ResizableState` owns live pane sizes. `LayoutTokens` owns defaults and constraints.
- `TableState` owns interaction/index state. `FilesController` owns selected `NodeId`. Delegate `refresh` must notify an owning entity or ancestor.
- `InputState` owns text editing. The feature controller owns validation and submission.
- `ActivityController` owns the authoritative `OperationList`; retained failure context is keyed by `RequestId` and never fabricates file identity or errors.
- `IntentRegistry` owns in-flight request IDs, retry eligibility, owning surface, workflow incarnation, object identity, terminal cleanup, stream-close transitions, and secret-exclusion rules. The task registry owns task/subscription handles and pruning.

Feature owner map:

| Feature controller | Backend snapshot/request lifecycle | Component-owned state |
| --- | --- | --- |
| `FilesController` | Folder/search results, generation, selected `NodeId`, thumbnail cache | `TableState`, row focus/menu state |
| `AccountsController` | Account list, storage stats, selected `AccountId`, reconnect/removal request | Row menu/form state |
| `SecurityController` | Recovery status, key version, operation request state | Password/form `InputState`, recovery-overlay workflow intent |
| `ActivityController` | `OperationList`, request correlation, cancellation eligibility | `ListState`, row progress presentation |
| `SettingsController` | `SettingsSnapshot`, `EnvironmentInfo`, save request | Radio/input state |
| `ShellController` | Status snapshots only | Sidebar value, title/status local state |

Do not create one entity per visual fragment. Use `RenderOnce` for value-like rows and sections; use entities only for retained behavior, input, selection, overlays, or async work.

### 4.3 Swappable theme and layout contracts

- `theme.rs` owns palette, typography, radii, status colors, shadows, hard offset, and `ThemeController::apply(mode)`.
- `layout.rs` owns shell structure, density, spacing, pane constraints, row geometry, and responsive rules. It exposes `LayoutSpec`/`LayoutTokens`.
- `UiState` stores `theme_mode` and `layout_profile`; switching either calls named controller methods and does not rewrite feature state machines.
- Feature views consume `cx.theme()` semantic roles and `LayoutTokens`; they import no concrete color, font literal, or shell dimension.
- Components consume tokens for display font, strong control border, hard offset, and status foreground/background pairs.
- Tests swap theme and layout independently and prove the same feature/component state survives.

### 4.4 Rendering rules

- `render` reads state and returns elements. It does not submit commands, mutate domain state, open overlays, clear inputs, or move focus.
- Repeated rows use stable domain IDs: `NodeId`, `AccountId`, `RequestId`, or vault/key IDs.
- Use `h_flex().items_stretch()` for full-height columns and `min_w_0()`/`min_h_0()` on shrinking children.
- One owner per scrollable region.
- Use kit components for their intended behavior; do not recreate menus, selects, tables, or dialogs from generic `div`s.
- `cx.notify()` once after a coherent state change.
- Async work starts from events/named methods, captures weak entities, and rejects stale results by generation, identity, and workflow incarnation.

### 4.5 Key material lifetime in the UI

Verified: `types` has **no** secret wrapper and no `zeroize` dependency; `protocol::SecretString` wraps `zeroize::Zeroizing<String>` and `RecoveryKeySet` is `[SecretString; 5]` (`crates/protocol/src/secret.rs`). `crates/ui-gpui/Cargo.toml` lists only `protocol`, `types`, `gpui-kit`, `thiserror` — no `zeroize`. `RecoveryKeys` (`crates/ui-gpui/src/recovery_keys.rs:5–9`) therefore zeroizes its `RecoveryKeySet` on drop, but **every copy made with `expose_secret()` is a plain `SharedString`/`Rope`/`String` and is dropped without zeroization**. Do not describe UI cleanup as zeroizing; describe it as dropping UI-owned copies.

| Where key material lives in the UI | Actual storage (pinned sources) | Cleanup possible today |
| --- | --- | --- |
| `RecoveryKeys` entity | `protocol::RecoveryKeySet` → `Zeroizing<String>` per key (`crates/ui-gpui/src/recovery_keys.rs:6`; `crates/protocol/src/secret.rs`) | Zeroized on drop already. Drop the entity on `Done`/successful confirmation/`VaultLocked`/programmatic close. |
| Password and recovery-key form fields | `component::input::InputState` is `InputBaseState<InputMode>` (`gpui-base-0.11.0/src/input/input/mod.rs:10`) and holds `pub(super) text: Rope`, plus `ime_original_text: Option<Rope>` and edit history (`gpui-base-0.11.0/src/input/base/state.rs:447,490,509`); `value()` returns `SharedString` at `:1683` | Drop the `InputState` entity; cannot zeroize the `Rope` without a new dependency (not approved). Minimize the lifetime of the plain `String` locals produced by `value().to_string()` in `boot_flow.rs:146–147,177,219–221` and `security_view.rs:77–79,93,103`. |
| Displayed keys / overlay text | `TextView`/`TextViewState` uses `SharedString` and `ListState`/`StyledText` (`gpui-base-0.11.0/src/text/state.rs:113+`); `Label::new` takes `SharedString` | Drop the view/state; no zeroization. Avoid duplicate key renderings. |
| Overlay builders | `open_recovery_dialog` clones the whole key set into the builder closure and into one `Clipboard` value per key via `key.expose_secret().to_owned()` (`crates/ui-gpui/src/shell/boot_flow.rs:261–310`); the failure message becomes a `SharedString` | Close the dialog and drop `self.recovery`; overlay content is discarded, not zeroized. Use entity-backed content so builder-owned copies do not outlive the workflow. |
| System clipboard | `component::clipboard::Clipboard::value(SharedString)` → `cx.write_to_clipboard(ClipboardItem::new_string(...))` (`gpui-component-0.11.0/src/clipboard.rs:80,145`) + per-key plain `String` from `expose_secret()` | Clipboard contents are outside UI ownership. The kit exposes no clear API; its 2-second timer only resets the check icon, not the clipboard. **No reliable auto-clear is claimed.** Minimum policy: warning copy. Any timed clear would be app-owned via `cx.write_to_clipboard` with an empty value and is explicitly not guaranteed. |

**Clipboard policy (Copy all keys, approved):** show explicit warning copy that keys remain in the system clipboard until overwritten or cleared by the OS; accept that lifetime. Give each key an object-scoped accessible name (e.g. "Copy recovery key 1"); never log values; **no timed clear** and no promise of automatic clearing.

---

## 5. Fonts and theme

### 5.1 Bundled fonts

Add approved **static instances** under:

```text
crates/ui-gpui/assets/fonts/
  syne/Syne-Bold.ttf
  onest/Onest-Regular.ttf
  onest/Onest-Medium.ttf
  jetbrains-mono/JetBrainsMono-Medium.ttf
  syne/OFL.txt
  onest/OFL.txt
  jetbrains-mono/OFL.txt
```

Rationale: the pinned Linux backend selects a face and loads it at `Weight::NORMAL` (`gpui-pre-wgpu-0.3.14/src/cosmic_text_system.rs:190–208,409–412`), so a single variable file can register while 400/500/700 all render the default instance. Apple has the same handle-selection limitation (`gpui-pre-apple-0.3.14/src/text_system.rs:142–178`). Static instances make face matching deterministic. The user-approved alternative is to bundle static instances derived from the named fonts, not different families.

Create `crates/ui-gpui/src/fonts.rs`:

- Embed bytes with `include_bytes!`; record upstream source, commit/release, and checksum in the implementation PR.
- Call `cx.text_system().add_fonts(...)` after `gpui_kit::init(cx)` and before opening a window.
- Linux `add_fonts` always returns `Ok(())` even when fontdb rejects every face (`cosmic_text_system.rs:329–335`; `fontdb-0.23.0/src/lib.rs:203–228`). After loading, validate that every required family is present and route missing families to the fatal surface.
- Verify registered family names with `TextSystem::all_font_names()` in a real-binary smoke test. Also verify rendered weight there; family presence alone is insufficient.
- Never log font bytes. Do not add a new stable error code without approval.
- A clean-font-environment smoke test is required to prove the bundled face—not a same-named system font—was used.

### 5.2 Theme ownership

Create `crates/ui-gpui/src/theme.rs`. Raw palette, typography, and shadow values exist only here. Layout geometry and density live in `crates/ui-gpui/src/layout.rs`.

Use `Theme::update`, not `Theme::global_mut`, so kit colors, renderable tokens, Base projections, and windows stay synchronized (`gpui-component-0.11.0/src/theme/mod.rs:275–355`).

Map Terrazzo roles:

| Design role | Kit semantic role |
| --- | --- |
| Paper | `background` |
| Plate | `surface` through `popover`/`popover_foreground` in this kit version |
| Sidebar/paper-2 | `secondary` or `sidebar` |
| Ink | `foreground` |
| Muted ink | `muted_foreground` |
| Ink primary | `primary` + `primary_foreground` |
| Rust selection/focus | `selection` + `ring` |
| Warning | `warning` is the foreground on `warningbg`. Target ≥4.5:1; the intended static token pairs are expected at 5.02:1 (light) and 5.45:1 (dark). These numbers are **test assertions in W1b**, not established plan facts: no implementation token exists yet, so W1b must compute and assert the ratios after tokens are created and fail if either is below 4.5:1. |
| Success/danger/info | Existing semantic roles plus explicit foreground/background pairs |
| Hairline | `border` |
| Enabled control boundary | `borderstrong` or dedicated `control_border`, at least 3:1 |
| Field edge | `input` |
| Hard offset | App-owned `TerrazzoThemeTokens.hard_offset` |

Set ordinary kit radii to zero. Keep Onest as the UI family and JetBrains Mono as the mono family. Use an application `DisplayText` component for Syne titles because kit `Theme` has no display-family field.

Switch `Theme::mode` first, then apply custom palette/fonts/radii in a second `Theme::update`; mode changes can reload a registered theme over same-closure edits. Apply semantic tokens for representable roles, then directly write legacy roles that do not round-trip through `apply_semantic_tokens`.

### 5.3 Layout, spacing, and elevation

`Theme::spacing_tokens()` returns the default scale, and `apply_semantic_tokens` does not persist custom spacing or elevation (`gpui-component-0.11.0/src/theme/mod.rs:606–630`). Keep product spacing/elevation in `LayoutTokens`/`TerrazzoThemeTokens`.

Rem-based helpers are required for product spacing and typography. Direct pixels are allowed only for documented physical boundaries and the base rem value. Kit `DataTable` body row height is fixed pixels from `Size::table_row_height()` (`gpui-component-0.11.0/src/sizing.rs:55–64`); compute a rem-derived `Size::Size(...)` and rebuild on rem change if 40 px must scale. Column widths are rebuilt from the delegate on `TableState::refresh` (`table/state.rs:759–769`); either mark lanes non-resizable or preserve user widths explicitly.

### 5.4 Typography roles

| Role | Face | Size/weight |
| --- | --- | --- |
| Display/window title | Syne | 1.75–2 rem, 700 static instance |
| Section title | Syne | 1.25–1.5 rem, 700 static instance |
| Body | Onest | 0.875 rem, 400 |
| Label/control | Onest | 0.75–0.875 rem, 500 |
| Key/hash/measure | JetBrains Mono | 0.75 rem, 500 |

Test zoom at 16 and 18 rem, including 69-character keys and dense rows.

---

## 6. Verified gpui-kit seams

| Need | Verified path and shape |
| --- | --- |
| Theme | `component::{ActiveTheme, Theme, ThemeMode}`; `Theme::update(cx, |theme| ...)` |
| Title bar | `component::TitleBar`; `TitleBar::window_options()`; Linux close via `.on_close_window(...)` |
| Sidebar | `component::sidebar::{Sidebar, SidebarMenu, SidebarMenuItem}`; controlled `.collapsed(bool)` |
| Status bar | `component::status_bar::StatusBar`; `.left(...)`, `.right(...)` |
| Resizable | `component::resizable::{h_resizable, resizable_panel, ResizableState}`; retain state with `.with_state(...)` |
| Button | `component::button::{Button, ButtonVariants}` |
| Input | `component::input::{Input, InputState, InputEvent}`; subscribe to retained state |
| Form | `component::form::{Form, Field}`; layout only, application owns submission |
| Choices | `radio::{Radio, RadioGroup}`, `checkbox::Checkbox`, `switch::Switch`; use RadioGroup for exclusive encryption modes |
| Select | `component::select::{Select, SelectState}` |
| File table | `component::table::{DataTable, TableState, TableDelegate}`; call `refresh`, then notify owner |
| Lists | `component::list::{List, ListState, ListDelegate}`; equal-height rows, index-keyed outer rows |
| Tree | `component::tree::{Tree, TreeState, TreeItem}` |
| Metadata | `component::description_list::DescriptionList` |
| Text | `component::text::{TextView, TextViewState}` |
| Textual status | `component::tag::Tag`; `Badge` only for counts/dots/icons |
| Progress | `component::progress::{Progress, ProgressCircle}`; `.value(f32)` is 0.0–100.0 and clamps |
| Overlays | `component::WindowExt`; `open_dialog`, `open_alert_dialog`, `open_sheet` |
| Clipboard | `component::clipboard::Clipboard` |
| Command palette | `component::command::{Command, CommandState, CommandItem}` |
| Tests | `#[gpui_kit::test]`; `TestWindowExt::{find, find_all, within}`; `TestQueryExt::{find_by_label, find_all_by_role}` on snapshots |

Important corrections:

- `Sizable` has no `medium()`; medium is default.
- `Input` has no inherent `on_change`; retain `InputState` and subscribe.
- `Form::horizontal()` changes label orientation, not field-grid direction.
- Plain `Dialog` defaults to close button, backdrop, and keyboard dismissal. Non-dismissible gates must set `.close_button(false).overlay_closable(false).keyboard(false)` explicitly.
- `DialogFooter` is not built from `button_props`; compose it or use `AlertDialog`.
- Overlay builders may rerun. Use entity-backed content/footer observing workflow state, or call `window.refresh()` outside render after builder-owned props change. Test update without reopening.
- `on_window_should_close` does not intercept `window.remove_window()` or `cx.quit()`. Wire every close entry point explicitly.
- `on_app_quit` cannot cancel quit.
- Headless `simulate_close` only invokes the should-close handler; it does not prove native close behavior or `QuitMode`.
- Headless resize does not enforce `window_min_size`.

---

## 7. Correctness baseline work units

### W0a — Recovery handoff contract

**Files:** `src/recovery_keys.rs`, `src/shell/boot_flow.rs`, `src/shell/commands.rs`, `src/shell/events.rs`, `src/shell/tests/{boot,events}.rs`, design frames 01/06/08/10/13/16b and their docs/exports.

**Work**

- Split `RecoveryConfirmation` and `RecoveryAcknowledgment`.
- Create/rotation: `Done`-only acknowledgment; no `ConfirmRecoveryKeysSaved`.
- Recovery unlock/regeneration: explicit confirmation with a retry policy while the journal remains pending.
- Configure all Dialog dismissal paths off for both gates.
- Implement one named `drop_ui_key_copies` method (name to be confirmed in the unit) for UI-owned recovery/password state; call it on `Done`, successful confirmation, declared `VaultLocked`, and programmatic close. It **drops** copies; it does not claim zeroization (§4.5). The `RecoveryKeys`/`RecoveryKeySet` wrapper already zeroizes on drop via `protocol::SecretString`.
- Implement Copy all keys with object-scoped accessible names, warning copy (keys remain in the system clipboard; no reliable auto-clear), and no logging (§4.5).
- Clearing the approved local "recovery set not acknowledged" flag on `Done` is W0h work; W0a implements only the UI behavior that does not depend on that flag.

**Failing test / acceptance**

- Create/rotation `Done` sends no confirmation and drops UI-owned copies.
- Failed confirmation retains keys, shows backend error, and allows an explicit new-request-ID retry.
- Escape/backdrop/close button cannot dismiss either gate.
- Declared `VaultLocked` drops keys.
- Window-shutdown invocation is owned by W2a and tested there.

### W0b — Render and boot lifecycle

**Files:** `src/shell/mod.rs`, `boot_flow.rs`, `boot_render.rs`, `actions.rs`, `overlay_state.rs`, `src/state/intent_registry.rs`, `src/state/mod.rs`, `src/shell/tests/*.rs`.

- Move input clearing, overlay open/close, focus changes, and command submission out of `render`.
- `IntentRegistry` records owning surface, workflow incarnation, and object identity.
- Gate root actions by boot surface and overlay presence.
- Add explicit entity-backed overlay content or refresh path.
- Avoid stale results from replaced security/mutation forms.

Tests prove two renders cause no side effects and results cannot mutate a replaced form.

### W0c — Event and request-stream closure

- Treat global-event closure as persistent core-unavailable/restart state; no resubscription.
- Treat request-stream closure as outcome unknown: clear in-flight UI state and require Refresh before retry.
- Remove the fake event Retry control.

### W0d — Stale query and task lifetime

Cover folder, search, move picker, boot, dashboard, accounts, operations, file detail, and thumbnail replies with generation plus session/workflow identity. Prune tasks/subscriptions in `src/state/task_registry.rs`. Include `destination.rs`, `commands.rs`, and `files_view.rs`.

### W0e — Stable identity and flag correctness

Store selection by `NodeId`/`AccountId`; reconcile indexes atomically with a feedback guard. Include `files_view.rs` and `mutations.rs`. Show session-only flag reasons in visual and accessibility state; never fabricate a checksum reason.

### W0f — Cancellation, search, and files retry

- Activity rows/transfers: cancel upload/download only.
- OAuth waiting: allow `ConnectAccount` cancellation as a separate workflow state.
- Never expose Cancel for delete/vault/key/settings commands.
- Send protocol default search limit with `None`.
- Add a real retry after failed folder query.

### W0g — Inert commands

Wire `Restore existing data` to the supported recovery-unlock path or remove it. Remove or implement `About Unifs`.

### W0h — Recovery handoff lifecycle contract — **approved parallel lane**

Approved as a parallel lane; it gates only W0a, W6b and W7 and does not hold the delivery sequence (§16). The decisions below are settled, not open proposals.

1. **Pending confirmation after restart → roll back.** On a pending `RecoverySetReplacement` journal at startup, discard the newly uploaded copies and keep the old set valid. This is achievable with current backend behavior: `rollback_recovery_replacement` deletes the new lookups and marks the journal failed (`crates/app/src/builder/app.rs:53–70`), and `recovery_lookups` is only replaced at confirmation (`crates/app/src/vault_recovery.rs:257`). There is **no resume command**. Document that after recovery unlock the used key stays valid until confirmation of the new set: unlock uploads new copies but does not delete the used copy or change `recovery_lookups` (`crates/app/src/vault_recovery.rs:281–366`); deletion happens in `confirm_recovery_keys` (`:252–255`).
2. **Recovery set not acknowledged after create/rotate → local per-device flag.** Persist the flag **before** the first destructive step (prune/upload), clear it only on `Done` or successful regeneration, and add no resume command — the remedy is **Regenerate**. Status bar and Security must distinguish "recovery copies present" from "user has acknowledged keys" and prompt regeneration when unacknowledged. Creation and rotation have no pending journal and no rollback API (`crates/app/src/vault_rotation.rs:368–416`; `crates/app/src/vault_create.rs:331–353`), so this is a local flag, not reuse of the confirmation journal. `ui-gpui` cannot write files directly; the flag is persisted through an injected `UiPorts` port or an additive local store owned by `desktop`/`app`, with no change to existing persisted formats (§2.2).
3. **ChangePassword late failure → copy only for v1.** UI copy "try your new password first, then your old one"; no backend state and no error-code change. Envelope publication is multi-step (`crates/app/src/objects.rs:163–177`), so distinct pre-/post-publish codes are a future option gated on an atomic publish point and explicit error-code approval (§2.2).

**Fault-injection acceptance (item 2):** persist the local flag first, then inject a crash **between prune and upload** in the rotation path (`crates/app/src/vault_rotation.rs:368` → `:390`) with the dev mock provider; relaunch and assert the unacknowledged prompt appears in both status bar and Security. Also cover a crash after upload but before `Done`.

**Regression acceptance (item 3):** fail `ChangePassword` after `new_envelope_uploaded` (`crates/app/src/vault_recovery.rs:139`) and assert the "try your new password first, then your old one" copy with no generic retry.

Do not claim W0a, W6b or W7 complete until the approved policy is implemented and the fault-injection and restart tests pass. Rotation rollback is explicitly **out of scope** (§2.1).

### W0i — Quota and failed-delete honesty

- Do not render exact quota numbers unavailable in `ErrorDto`; use qualitative placement copy unless structured error context is approved.
- Define an incomplete-deletion state with retained `NodeId` context and no invented resume action.
- Add failure-after-`Deleting` and quota-missing-context regressions.

---

## 8. Bootstrap, theme, layout, and shell

### W1a — Static fonts

Bundle the static instances in §5.1, validate family presence after loading, and run a clean-environment real-binary weight check.

### W1b — Theme controller

Create `theme.rs` and `state/ui_state.rs`; register `ui_state` in `state/mod.rs`. This unit is the sole owner of `ui_state.rs`; W2b consumes it. **Failing tests first:** compute contrast from the created token pairs and assert warning-on-`warningbg` ≥4.5:1 (target 5.02:1 light, 5.45:1 dark from `design/terrazzo-tokens.css:25–27,79–81`) and enabled control boundary ≥3:1. The 5.02/5.45 values are assertions, not pre-existing facts; no implementation token exists until this unit lands. Maintain dark tokens without a user-visible appearance toggle (accepted cost, §15).

### W1c — Layout tokens and UI state

Create `layout.rs`; store active profile/destination/origin in `UiState`. Live pane sizes remain in `ResizableState`. Keep Sidebar collapse out of `UiState`.

### W1d — Bootstrap, fatal startup, environment, and window lifecycle

- Keep public `run(core, ports)` returning `()`, but add a UI-owned `StartupOutcome` sink or `run_with_outcome` so desktop can observe fatal failure and set a nonzero exit status after normal cleanup.
- Map `AppError` code/kind through the UI catalog; there is no `AppError::message()`.
- Normal startup failure opens the shared fatal surface. If fatal-window creation also fails, log a sanitized diagnostic, call `cx.quit()`, and report failure through the outcome sink.
- Add `EnvironmentInfo` to `UiPorts`: config path, data directory, cache directory, `gdrive_configured`. W1d is the sole owner; later units consume it.
- Set 1280×800 default, 1024×700 minimum, handle `open_window` errors, and configure `QuitMode::LastWindowClosed`.

### W2a — Unified close/quit policy

Register `Window::on_window_should_close`, Linux `TitleBar::on_close_window`, and replace direct `cx.quit()` with one `request_close` path. Veto or warn for every active side-effecting operation and every pending recovery gate. Preserve recovery keys through programmatic close cleanup.

### W2b — Shell, navigation, and status

**Files:** `src/shell/{mod,actions,destination,dashboard_view,accounts_view,security_view,settings_view}.rs`, `src/components/{sidebar_state,section,rule}.rs`, consume `src/state/ui_state.rs` from W1b, `src/shell/tests/*.rs`.

- Replace `Destination::Dashboard/Files` with `Drive` and `Activity`; update actions, menus, focus order, and tests. Remove the dashboard card screen; redistribute its content as follows (`design/design-rationale.md:5`: "accounts, activity, security and settings are ruled registers rather than dashboard cards"):
  - **Storage stats** (`GetStorageStats`: used/available/reserved and per-account usage) → **Accounts** (`AccountRow` plus an aggregate summary; frames `35` and `17`). Capacity is already rendered per account in `crates/ui-gpui/src/shell/accounts_view.rs:166–176`; do not duplicate it in Drive.
  - **Sync line and pending-change count** → **status bar** on every workspace frame (`Shell/Default`, `34`), using the existing `StatusBar` at `crates/ui-gpui/src/shell/mod.rs:229–238`.
  - **Recovery copies present, acknowledgment state and encryption default** → **Security** (frames `10`, `13`, `16b`); the status bar carries only a compact presence/acknowledgment hint. Both distinguish "copies present" from "user acknowledged keys" using the approved local per-device flag (§7 W0h).
  - **Flagged-file list** → **Drive** file rows (frames `17`, `19`, `22`), folded into W0e flag visuals; it is session-only state and must say so.
  - No separate "dashboard summary" frame remains; `Activity` (frames `42–45`) owns operations via W9, not stats.
- Compose `TitleBar`, `Sidebar`, content, and `StatusBar` from `LayoutSpec`.
- Keep kit Sidebar width/collapse as sole sidebar geometry owner; use resizing for content/detail.
- Expose stable row actions: Cancel on upload/download, View details on failed operations.

---

## 9. Shared application components

Create `crates/ui-gpui/src/components/`:

| Component | Responsibility |
| --- | --- |
| `SectionHeader` | Syne title, muted description, owned rule |
| `Rule` | Hairline or strong boundary owner |
| `Register` | Ruled account/activity/security rows |
| `FileRow` | Stable columns, selection, status `Tag`, trailing menu |
| `AccountRow` | `AccountId`, role/status/capacity, row menu |
| `TransferRow` | `RequestId`, single supported progress unit, state, allowed Cancel |
| `OperationRow` | `OperationSummary` fields only |
| `ErrorRow` | Code, exact `ErrorKind`, message, command-aware next action |
| `RecoveryKeyRow` | Mono key text, labeled Copy, copy-all command |
| `EmptyState` | One explanation and one valid action |
| `DisplayText` | Syne title role |
| `FormField` | `Form` + `Field`, visible label/description/validation |

W3 owns only shared primitives and row contracts. FileRow is implemented in W4, TransferRow in W5, AccountRow in W8, OperationRow in W9, ErrorRow shared with W10.

Do not fork or patch gpui-kit. If a standard component cannot express a valid recurring pattern, wrap it in an application component.

---

## 10. Screen work units

### W3 — Shared registers and primitives

Ruled section/register primitives, Tag/Badge policy, stable row contracts, loading/empty/error/full variants.

### W4 — Drive read slice

Frames 17–20, 34, 54. Keep `DataTable`; selected `NodeId`; folder-empty versus search-no-match; default search limit. File detail is a separate W4b unit.

### W4b — File detail and return path

Frames 21–22. Use `DescriptionList`, `TextView`, thumbnail `img`. Preserve origin folder/query, selection, scroll, and a visible `Back to Drive` or persistent detail pane. No Open, repair, timestamp, replacement, or invented flag action.

**W4b manual checklist (real binary, user-run):**

1. Launch `RUST_LOG=info cargo run -p desktop` with the bundled fonts and open any text-heavy screen.
2. Confirm the rendered UI uses the bundled faces, not a system font: compare Syne bold titles, Onest body/labels, and JetBrains Mono keys against the design; the real-binary smoke must read `TextSystem::all_font_names()` (or the equivalent startup log) and show `Syne`, `Onest`, `JetBrains Mono`.
3. Run `fc-list | grep -Ei 'Syne|Onest|JetBrains Mono'` and record whether any same-named system copies are installed. If present, repeat the check in a clean font environment so a system face cannot mask a missing bundled face.
4. Verify weights render distinctly (Syne 700, Onest 400/500, JetBrains Mono 500) at 16 rem and 18 rem.
5. Record font family, weight, OS, and whether system copies existed in the W4b report.

### W5 — File mutations

Frames 23–27. Form/Field for create/rename/move with controlled RadioGroup encryption override; AlertDialog delete with provider-removal caveat; injected file dialogs; metadata port for preselection sizes.

### W5b — Transfers and failure states

Frames 28–33. Show one supported progress unit at a time; no aggregate bytes unless a UI-owned batch model is introduced with a metadata port. Cooperative cancellation only for upload/download. Refresh gate before whole-batch rerun. Qualitative quota copy.

### W6 — Onboarding and vault creation

Frames 01–11. Acknowledgment-only key handoff; no false OAuth success; supported OAuth waiting state; retry-safe ordinary flows only.

### W6b — Unlock and recovery unlock

Frames 02–03/11. Recovery unlock uses confirmation; late failure requires refreshed state, and the used key stays valid until confirmation of the new set (§7 W0h item 1). No password-at-launch or strength policy.

### W7 — Security

Frames 10–16b. Split password change, regeneration, and rotation; no generic retry after side effects; non-atomic confirmation copy; rotation acknowledgment; local-metadata caveat. Update `KNOWN_ISSUES.md` rotation wording in this unit.

- **ChangePassword late failure (review item 2):** approved copy-only for v1: "Password change may have succeeded. Try your new password first, then your old one." Do not offer a generic Retry; no backend state and no error-code change. Regression test: fail after `new_envelope_uploaded` (`crates/app/src/vault_recovery.rs:139`) and assert the copy appears. Distinct codes are a future, separately approved change (§2.2).
- **Unacknowledged recovery set:** show "keys not yet acknowledged" and a regeneration prompt in Security, distinct from "copies present"; depends on W0h implementation and ships only after it lands.
- Gated on W0h implementation (§16); do not schedule before it.

### W8 — Accounts

Frames 35–41. Stable `AccountId` callbacks; typed-email removal; Master removal supported with high-risk copy; no UI block; scoped reconnect identity copy. Update frames 39/40/49, README, inventory, and open questions.

### W9 — Activity

Frames 42–45. Query authoritative `GetOperations`; render `OperationSummary` fields only; separate failure detail by `RequestId`; visible Cancel/View details; handle unknown/finished cancel errors; keep in-memory-registry limitation copy.

### W10 — Settings, errors, and environment

Frames 46–53. RadioGroup plus explicit Save for encryption default; read-only environment paths with Copy path; exact stable `ErrorKind` names; specific-code → namespace → kind fallback; structured recovery actions consistent with retry policy. Treat frames 49–53 as reference/handoff surfaces, not product destinations. Relabel W10 as **UI-complete**, not release candidate, until W0h, keyring, and provider-delete release gates are resolved.

### W11 — Verification

Verify 1024×700/1280×800, 16/18 rem, light/dark tokens, focus rings, disabled/loading/error states, keyboard paths, reduced motion, and real-binary screenshots. W11 is verification-only; fixes are separate approved work units.

---

## 11. File-level change plan

### New files

```text
crates/ui-gpui/src/fonts.rs
crates/ui-gpui/src/theme.rs
crates/ui-gpui/src/layout.rs
crates/ui-gpui/src/startup.rs
crates/ui-gpui/src/state/ui_state.rs
crates/ui-gpui/src/state/intent_registry.rs
crates/ui-gpui/src/state/task_registry.rs
crates/ui-gpui/src/components/{mod,sidebar_state,section,rule,register,file_row,account_row,transfer_row,operation_row,error_row,recovery_key_row,empty_state,request_card,display_text,form_field}.rs
crates/ui-gpui/src/shell/{file_detail,overlay_state}.rs
crates/ui-gpui/src/shell/tests/{boot,events,files,settings,transfers,activity,overlay}.rs
crates/ui-gpui/assets/fonts/**
```

### Existing files to modify

```text
crates/ui-gpui/src/lib.rs
crates/ui-gpui/src/ports.rs
crates/ui-gpui/src/boot.rs
crates/ui-gpui/src/onboarding.rs
crates/ui-gpui/src/unlock.rs
crates/ui-gpui/src/recovery_keys.rs
crates/ui-gpui/src/files.rs
crates/ui-gpui/src/catalog.rs
crates/ui-gpui/src/error.rs
crates/ui-gpui/src/state/mod.rs
crates/ui-gpui/src/shell/{mod,actions,destination,boot_flow,boot_render,commands,events,files_view,mutations,transfers,dashboard_view,accounts_view,security_view,settings_view}.rs
crates/desktop/src/{main,ports}.rs
KNOWN_ISSUES.md
```

No deletions without proof that no supported behavior depends on them.

---

## 12. Data, commands, and failure handling

### Queries

- Every asynchronous reply carries generation plus session/workflow identity.
- Global-event overflow invalidates cached state and re-queries.
- Global-event closure is fatal core-unavailable/restart state.
- Thumbnail failures remain nonfatal.
- Search sends `None` for default limit and shows honest count/boundary copy.
- Activity loads `GetOperations` from the authoritative core registry.

### Commands and retry policy

| Command | Retry policy |
| --- | --- |
| Upload batch | Explicit whole-batch rerun only after successful Refresh; new request ID; earlier files may exist. |
| Download | May retry with a new request ID and a newly confirmed destination. |
| ConnectAccount / reconnect | Retry after an explicit failure while no account was stored; OAuth cancel is supported. |
| Ordinary UnlockVault | Retry from controlled form input after backend failure. |
| UnlockWithRecoveryKey, ChangePassword | No generic retry after envelope publication/copy upload; require refreshed state. ChangePassword uses the approved copy-only v1 message (§7 W7); no resume command. |
| CreateVault, RotateVaultKey, RegenerateRecoveryKeys | No generic retry after side effects. |
| ConfirmRecoveryKeysSaved | Retry is allowed only while the backend reports a pending replacement journal; otherwise refresh. |
| Disconnect/Remove | Refresh first; retry only for explicitly safe errors. Master late failures default to no rerun. |
| Folder/rename/move/delete/settings/cancel | No automatic retry; user issues a fresh command after refresh when appropriate. |

Do not retain secret-bearing command contexts in a generic retry registry. A pre-acceptance same-ID retry for `CommandBusFull`/`QueryBusFull` is the only same-ID exception (`crates/ui-gpui/src/state/bus.rs:72–101`).

Transport closure uses “connection lost; outcome unknown; refresh required,” not “failed.”

### Recovery workflows

| Workflow | Key screen | Confirmation command | Acknowledgment state (W0h) |
| --- | --- | --- | --- |
| Fresh vault creation | Acknowledgment | No | Set on upload, cleared on `Done` |
| Recovery unlock | Confirmation | Yes | Not applicable (confirmation gate) |
| Regenerate recovery keys | Confirmation | Yes | Not applicable (confirmation gate) |
| Rotate vault key | Acknowledgment | No | Set on upload, cleared on `Done` |

Confirmation copy says previous lookup IDs are deleted during confirmation and deletion may be partial if the command fails. Keep the new keys visible after every failure. Acknowledgment copy must warn that the keys remain in the system clipboard after Copy all keys (§4.5); no auto-clear is promised.

`ChangePassword` late failure uses a separate UI state: "Try your new password first, then your old one." No generic retry; copy-only for v1, no backend state or error-code change (§7 W0h item 3).

### Error presentation

`ErrorRow` has message plus command-aware next action. The catalog keeps specific code → namespace → kind precedence. No raw code is the only explanation. Unknown codes get readable fallback copy. Numeric `retry_after_ms` is displayed when present; no scheduled retry.

---

## 13. Testing strategy

### Unit tests

Theme role mapping and token contrast (W1b asserts warning ≥4.5:1 and control boundary ≥3:1 from the created tokens); layout swaps; state ownership; progress formatting; catalog precedence; query generations; selection reconciliation; recovery workflow type/policy; cancellation eligibility; desktop/fatal mapping; clipboard warning-copy text and object-scoped Copy names.

### GPUI UI integration tests

Use `#[gpui_kit::test]`, stable IDs, `TestWindowExt`, and `TestQueryExt`. Cover focus, Enter, masking, controlled choices, table identity, overlays, object-scoped Copy names, empty states, disabled/loading/failure states, theme/layout swaps, detail return paths, real row actions, and dynamic content updates without reopening.

### Fake-core contract tests

Script exact query/request sequences; hold terminal events; test stream closure as unknown; stale replies; duplicate submit; recovery acknowledgment/confirmation; failed confirmation retry; command-specific retry; global overflow; no global resubscription.

**W0h fault-injection and regression tests (approved):**

- Persist the local acknowledged flag, crash **between prune and upload** in `vault_rotation.rs:368 → :390` with a fault-injecting dev mock provider, relaunch, and assert the "recovery set not acknowledged" prompt appears in status bar and Security. Also cover a crash after upload but before `Done` (review item 1).
- Restart with a pending `RecoverySetReplacement` journal and assert rollback discards the new copies and keeps the old set usable; document/assert the used recovery key stays valid until confirmation after recovery unlock.
- Fail `ChangePassword` after `new_envelope_uploaded` and assert the "try your new password first, then your old one" copy and no generic Retry (review item 2).
- Existing boot/relaunch regression: `crates/desktop/src/tests.rs:206` and `crates/ui-gpui/src/shell/tests/boot.rs:384–422` already pass on the baseline; keep them green, do not duplicate.

### Real-binary and manual tests

- Fonts: family and rendered weight on Linux/macOS/Windows, clean-font-environment check.
- Native close/Quit, minimum-size enforcement, CSD/SSD, pixels, clipboard, keyring, OAuth, file dialogs.
- 1024×700 and 1280×800 screenshots at 16/18 rem in light and dark proof.
- Real Google accounts are tested by the user only.

Automated semantics do not prove pixels or native behavior; report evidence separately.

---

## 14. Accessibility and performance

- Every action keyboard-reachable; focus order follows task order; focus visible and restored.
- Status is text plus optional icon/color, never color alone.
- Warning text ≥4.5:1 and enabled control boundaries ≥3:1 are **W1b test assertions on created tokens**, not assumed values; focus rings have physical room.
- Numeric hit-area floor: 24×24 logical pixels at base scale, with 32/40 defaults retained where possible.
- Search has a persistent visible label; repeated Copy and ellipsis actions have object-scoped accessible names.
- Announce terminal errors/status via the supported GPUI/platform mechanism; if unavailable, record the limitation rather than claiming WCAG 4.1.3.
- Virtualize large collections; no full-list clone per render; bounded thumbnails; explicit cache invalidation owners.
- Honor reduced motion for sidebar, resize, overlay, and alert transitions.

---

## 15. Risk register

| Risk | Mitigation |
| --- | --- |
| Static font licensing/assets | Pin sources, include OFL, record checksums, verify per-platform rendering. |
| Fatal window cannot open | Outcome sink, sanitized stderr, `cx.quit()`, nonzero desktop exit. |
| Recovery restart/failure | Approved W0h policy: roll back pending `RecoverySetReplacement` on restart; used recovery key stays valid until confirmation after recovery unlock. Rotation rollback is out of scope (§2.1). |
| Unacknowledged recovery set after create/rotate | Approved local per-device flag persisted before prune/upload, cleared on `Done` or successful regeneration; fault-injection test covers crash between prune and upload; remedy is Regenerate, not resume. |
| ChangePassword late-failure ambiguity | Approved copy-only v1 ("try new, then old"); regression test after envelope publication. Distinct error codes require atomic publish and separate approval. |
| Key material in UI copies | Drop UI-owned copies (§4.5); never claim zeroization outside `protocol::SecretString`; clipboard warning copy only, OS lifetime accepted, no timed clear. |
| Dark tokens without a toggle | **Confirmed accepted by the user:** maintain and test dark tokens with no user-visible appearance toggle; frame 53 remains a reference proof, not a shipped setting. |
| Master-removal verification gap | Explicit high-risk copy, no generic late retry, separate backend release gate or explicit acceptance. |
| Quota numbers unavailable | Qualitative copy unless structured error context is approved. |
| Failed delete hidden | Incomplete-deletion state with no invented retry. |
| Global receiver cannot resubscribe | Fatal core-unavailable state. |
| Unknown stream outcome | Outcome unknown + Refresh, not failure. |
| Recovery confirmation non-atomic | Honest partial-deletion copy and fault-injection tests. |
| Stale replies | Generation, identity, session, and workflow incarnation. |
| Overlay staleness | Entity-backed content or `window.refresh()`; update tests. |
| Backend release blockers | W10 is UI-complete, not release candidate. |

---

## 16. Delivery sequence

**Parallel lane, not a blocker:** W0h is approved (§7 W0h); implement it in parallel with step 1. Its only remaining open items are the future error-code/atomic-publish change and the local-flag persistence location (§2.2), neither of which holds the delivery sequence. W0h gates only W0a, W6b and W7; the first manual milestone ships before it is required.

1. **W0b, W0c, W0d** — render/boot lifecycle, stream closure, stale queries/task lifetime. The reported boot/session symptom is already fixed on the baseline (§2); keep the cited tests green, no W0 unit needed for it.
2. **W1a, W1b, W1c, W1d** — static fonts, theme tokens (with contrast assertions), layout, bootstrap/window lifecycle.
3. **W2b** — shell, navigation, status bar. First working shell; no dashboard card screen (§8 W2b).
4. **W4** — read-only Drive on the dev mock provider. **First manual milestone.** W4b (file detail and return path) follows immediately.
5. **W0e, W0f, W0g, W0i** — stable identity/flag honesty, cancellation/search/retry, inert commands, quota/failed-delete honesty.
6. **W2a** — unified close/quit policy.
7. **W3** — shared primitives and row contracts.
8. **W5/W5b** — file mutations, transfers and failure states.
9. **W8** — accounts (storage stats land here).
10. **W9** — activity (authoritative `GetOperations`; closes gap #13).
11. **W10** — settings/errors/environment. First **UI-complete** milestone.
12. **W11** — verification and separately approved fix units.
13. **After W0h implementation:** **W0a** (recovery handoff contract), then **W6/W6b** (onboarding and unlock/recovery) and **W7** (security). Do not schedule these before W0h lands.

Release readiness still requires W0h, keyring, and provider-delete gates.

**Per-unit discipline (AGENTS.md cycle):** announce the unit, write a failing test (regression test first for bugs), implement, run the full gate (§17), present root cause/files/tests/gate results without committing, wait for approval, then make **one** Conventional Commit. Never batch work units in one commit, never commit without approval, never start the next unit before the previous one is committed.

**Citation re-verification rule:** before starting each work unit, re-verify every `file:line` citation it relies on against the current commit (`git rev-parse HEAD`); if code and a citation disagree, report the conflict and stop that unit instead of guessing. Line numbers in this plan are a snapshot taken at the baseline in §1.

---

## 17. Full gate and definition of done

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace --all-targets
cargo deny check
bash scripts/check-dependency-rules.sh
```

Before merge into `main`:

```bash
cargo audit
cargo llvm-cov --workspace --all-targets
```

A UI work unit is done when:

- The behavior test was written first and fails for the right reason.
- Every `file:line` citation relied on by the unit was re-verified against the current commit before work began (§16).
- The full gate is green and coverage remains ≥85%.
- Keyboard, focus, disabled/loading/error states, and overlay behavior are verified.
- Light/dark tokens and minimum-window geometry are checked.
- No protocol, persisted format, crypto parameter, error code, golden file, crate, or dependency rule changed without approval.
- No secret, real credential, or real account data appears in code, tests, logs, or screenshots.
- The user approved the work unit before commit.

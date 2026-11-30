# Unifs desktop design

Terrazzo high-fidelity desktop redesign for Unifs, built in FigCraft from the current Rust behavior. The existing `unifs-ui-gpui` layout, screens and styling were not used as a reference. The previous Vault Ledger design is preserved intact under `vault-ledger/`.

This package is the visual reference for the implementation plan in `gpui-kit-build-plan.md`. Frames 49–53 are reference/handoff documents, not product destinations.

## Deliverables

- `unifs-desktop.figcraft` — active native FigCraft file, 8 pages, 67 frames, 47 semantic variables.
- `exports/*.png` — 67 PNG exports at 2× resolution.
- `terrazzo-tokens.css` — Hallmark-stamped light/dark token export with production font targets.
- `vault-ledger/` — archived previous design, 66 PNGs and its original notes.
- `feature-inventory.md` — code-cited feature, state, error and limitation checklist mapped to designed coverage.
- `design-rationale.md` — Terrazzo direction and Hallmark translation.
- `open-questions.md` — behavior, contract and release decisions.
- `figcraft-tool-notes.md` — MCP surface and construction conventions used.
- `gpui-kit-build-plan.md` — code-derived implementation plan, work units, API seams, and test gates.

## Direction

**Terrazzo specification ledger.** Off-white paper, near-black ink, rust as the one decorative signal, square surfaces, 2 px ink rules and hard-offset elevation. The file list is the primary object; accounts, activity, security and settings read as ruled registers. Security remains state, not alarm. The derived dark theme uses warm near-black surfaces, bone ink and lifted rust rather than an inverted palette.

The shell is `TitleBar + Sidebar + resizable Content + StatusBar`. File work is compact and column-aligned; onboarding and reconnect flows use white request cards with square fields and hard offsets. Destructive decisions keep explicit consequences and use rust danger outlines. Every screen was rendered through FigCraft after the redesign and checked for alignment, hierarchy, overflow, contrast and state honesty.

## Fixture data

All account identities, email addresses, local paths, file sizes, request IDs, hashes and recovery keys in the design are nonfunctional sample data. Recovery-key fixtures use the real 69-character shape but cannot unlock a vault. Each top-level frame also carries a fixture-data metadata note. **Fixture disclaimers must never appear in production copy**; they are metadata only.

## gpui-kit mapping

| Design surface | gpui-kit implementation path | Notes |
| --- | --- | --- |
| Window shell | `TitleBar`, `Sidebar`, `Resizable`, `StatusBar` | Application composition; not a single kit component. Kit Sidebar owns collapse width for v1. |
| Primary/secondary/quiet/danger actions | `Button`, `ButtonGroup`, `DropdownButton` | One filled primary per decision area. |
| Fields and password entry | `Input` + retained `InputState`, `Form`, `Field` | Mask secrets; no password-strength policy is invented. |
| Choices | `RadioGroup`/`Radio`, `Checkbox`, `Switch`, `Select` | RadioGroup for encryption modes; Switch only for an immediate setter. |
| File list | `DataTable` delegate | Custom row presentation, kit-owned scrolling/selection/keyboard behavior. |
| Accounts and operations | `List`/`DataTable` delegates | Stable domain IDs, aligned metadata lanes. |
| Textual status | `Tag` | `Badge` is a count/dot/icon overlay, not a text pill. |
| Feedback | `Alert`, `Spinner`, `Skeleton`, `Progress` | Inline alerts for current-task problems; deterministic progress only with a known total. |
| Overlays | `Dialog`, `AlertDialog`, `Sheet`, `Menu`, `Command` | Dismissible overlays restore focus; recovery gates explicitly disable all dismissal paths. |
| File detail | `DescriptionList`, `TextView`, `img` | Uses `GetFile` and `GetThumbnail`; preserves origin folder/query. |
| Recovery keys | `TextView` + `Clipboard` + application layout | Full-width monospace rows with object-scoped Copy and a copy-all command. |
| Error catalogs | Application catalog over `ErrorDto` | Specific code → namespace → kind fallback with command-aware next action. |
| Theme | `cx.theme()` semantic tokens + rem scale | Raw palette values exist only in the theme/token layer. |

## Pinned gpui-kit 0.11.0 seams

| Need | Exact Rust path | Verified shape |
| --- | --- | --- |
| Buttons | `gpui_kit::component::button::{Button, ButtonGroup, DropdownButton}` | `Button::new("save").label("Save").primary()` |
| Text fields | `gpui_kit::component::input::{Input, InputState}` | Retain `InputState` and its subscription. |
| Form layout | `gpui_kit::component::form::{Form, Field}` | `Form::new().child(Field::new().label("Name").child(input))` |
| Choices | `radio::{Radio, RadioGroup}`, `checkbox::Checkbox`, `switch::Switch` | Controlled values with `on_change`. |
| File table | `table::{DataTable, TableState, TableDelegate}` | `TableState::new(delegate, window, cx)`; call `refresh` then notify owner. |
| Lists | `list::{List, ListState, ListDelegate}` | Equal-height rows; resolve indexes to domain IDs synchronously. |
| Shell | `component::{TitleBar, WindowExt}`, `sidebar::Sidebar`, `status_bar::StatusBar`, `resizable::{h_resizable, ResizableState}` | Compose regions; `ResizableState` owns live pane sizes. |
| Overlays | `component::WindowExt`, `dialog::Dialog`, `sheet::Sheet` | Builders may rerun; use entity-backed content or `window.refresh()`. |
| Status | `component::tag::Tag`, `gpui_kit::{Icon, IconName}` | Text plus icon; color is never the only signal. |
| Progress | `component::progress::{Progress, ProgressCircle}` | `value(f32)` is 0–100 and clamps. |
| Detail metadata | `component::description_list::DescriptionList`, `text::TextView` | Application composes fields. |
| Clipboard | `component::clipboard::Clipboard` | Copy full key text; never log it. |
| Theme and scale | `component::theme::Theme` via `cx.theme()` | Use `Theme::update`; custom spacing/elevation stay app-owned. |

## Custom (non-kit) work to implement

1. Unifs shell, unified close/quit policy, and minimum-window layout.
2. Row delegates/presentations with stable domain identity.
3. Full-width recovery-key rows, copy-all command, and non-dismissible handoff gates.
4. Typed-email secondary account removal and **backend-supported Master removal** with high-risk consequence copy. Target-content verification is a separate release gate, not a UI-only block.
5. Honest catalog copy: no repair/replacement, no scheduled retry, no unsupported Lock action.
6. Dark-theme semantic token proof; no product appearance setting.
7. Cooperative-cancellation copy for upload/download/OAuth only; numeric wait guidance without scheduling.
8. Search empty/no-match/boundary copy; no filter chips.
9. Local metadata and plaintext-file exposure notes.
10. Pending recovery-handoff lifecycle contract; see W0h in the implementation plan.

## Frame index and feature coverage

Frame numbers are stable design labels. Every listed frame has a matching 2× PNG. Frames 49–53 are reference material.

### 00 — Cover & direction

| Frame | PNG | Covers |
| --- | --- | --- |
| 00 Cover & Direction | `00-Cover-Direction.png` | Design thesis, deliverables, page index. |

### 01 — Design system

| Frame | PNG | Covers |
| --- | --- | --- |
| Icon library / Lucide | `01-Icon-library-Lucide.png` | One 16 px outline family mapped to `Icon`/`IconName`. |
| Component library / gpui-kit mappings | `01-Component-library-gpui-kit-mappings.png` | Buttons, textual-status `Tag`, input, search, nav item, section header, inline alert. |
| Data components / rows and utilities | `01-Data-components-rows-and-utilities.png` | File/account/transfer rows, empty state, recovery-key row, progress. |
| Shell/Default | `01-Shell-Default.png` | Title bar, persistent sidebar, content region, status bar. |
| Design tokens / type / spacing / mapping | `01-Design-tokens-type-spacing-mapping.png` | Light/dark palette, type roles, spacing, radii, controls, kit mapping. |
| Overlay components / dialogs and notifications | `01-Overlay-components-dialogs-and-notifications.png` | Default and destructive dialog surfaces. |
| Selection controls / radio checkbox switch | `01-Selection-controls-radio-checkbox-switch.png` | Radio for exclusive choices, checkbox for independent confirmation, switch for immediate setting. |
| ErrorRow/Default | `01-ErrorRow-Default.png` | Dense error-catalog row used by reference catalogs. |
| RecoveryKeyRow/Default | `01-RecoveryKeyRow-Default.png` | Full-width monospace key row with object-scoped Copy. |

### 02 — Onboarding / first run

| Frame | PNG | Covers |
| --- | --- | --- |
| 01 Welcome / no vault | `01-Welcome-no-vault.png` | SYS-01, ACC-02, VLT-01, save recovery keys. |
| 02 Locked vault / wrong password | `02-Locked-vault-wrong-password.png` | SYS-02/04/05, VLT-04, account reconnect. |
| 03 Recovery unlock | `03-Recovery-unlock.png` | VLT-05, accepted recovery text, new password, replacement keys. |
| 04 Connect account | `04-Connect-account.png` | ACC-02/06, OAuth scope and storage boundaries. |
| 05 OAuth waiting | `05-OAuth-waiting.png` | ACC-02/11, supported waiting/cancel states only. |
| 06 Create vault | `06-Create-vault.png` | VLT-01, encryption default, plain/encrypted honesty. |
| 07 Creating vault | `07-Creating-vault.png` | VLT-02, indeterminate work, no unsafe cancel. |
| 08 Recovery keys | `08-Recovery-keys.png` | VLT-03/09, acknowledgment only; `Done`; no backend confirmation. |
| 09 OAuth cancelled / failed | `09-OAuth-cancelled-failed.png` | ACC-11, ERR-06, retry/back path. |
| 10 Vault creation / failed | `10-Vault-creation-failed.png` | VLT-08, ERR-02, best-effort cleanup warning, no generic retry. |
| 11 Recovery unlock / key rejected | `11-Recovery-unlock-key-rejected.png` | VLT-05/06, invalid-key message. |

### 03 — Vault & security

| Frame | PNG | Covers |
| --- | --- | --- |
| 10 Security overview | `10-Security-overview.png` | SEC-05, VLT-07, copies present not verified. |
| 11 Change password | `11-Change-password.png` | SEC-01, envelope wrap only; no strength policy. |
| 12 Regenerate recovery keys / warning | `12-Regenerate-recovery-keys-warning.png` | SEC-02/06, old keys valid until confirmation begins. |
| 13 Replacement recovery keys | `13-Replacement-recovery-keys.png` | SEC-02, confirmation command, non-atomic deletion warning, no `Not yet`. |
| 14 Rotate vault key / warning | `14-Rotate-vault-key-warning.png` | SEC-03/04/06, File Keys unchanged, old metadata history removed. |
| 15 Rotation progress | `15-Rotation-progress.png` | SEC-03, OPS-02, no cancel once underway. |
| 16 Sync paused for rotation | `16-Sync-paused-for-rotation.png` | SYN-01/05, local reads available, metadata commits wait. |
| 16b Rotation complete / recovery keys | `16b-Rotation-complete-recovery-keys.png` | SEC-03, old copies pruned, acknowledgment only, no backend confirmation. |

### 04 — Drive / files

| Frame | PNG | Covers |
| --- | --- | --- |
| 17 Drive / populated | `17-Drive-populated.png` | DRV-01/02/12, ACC-08, encryption/status/parts, flagged row. |
| 18 Drive / empty | `18-Drive-empty.png` | DRV-01, useful empty state and next actions. |
| 19 Drive / loading | `19-Drive-loading.png` | DRV-01, skeleton lanes, disabled actions. |
| 20 Search / results | `20-Search-results.png` | DRV-03, prefix-token behavior and default limit. |
| 21 File detail | `21-File-detail.png` | DRV-02/04/05/15, origin-preserving detail, MIME/key/hash/media. |
| 22 File detail / flagged | `22-File-detail-flagged.png` | DRV-13/14, integrity reason, no repair claim. |
| 23 Create folder | `23-Create-folder.png` | DRV-06, virtual folder semantics. |
| 24 Rename | `24-Rename.png` | DRV-07, sibling uniqueness and root protection. |
| 25 Move | `25-Move.png` | DRV-08, destination and invalid-move rules. |
| 26 Delete / confirmation | `26-Delete-confirmation.png` | DRV-09, provider deletion may be incomplete; no recycle bin. |
| 27 Upload files | `27-Upload-files.png` | DRV-10, sequential files, encryption override, no replacement. |
| 28 Upload / progress | `28-Upload-progress.png` | OPS-01/02/03, one supported progress unit, cooperative cancellation. |
| 29 Upload / partial failure | `29-Upload-partial-failure.png` | OPS-05, earlier files may exist, refresh gate before rerun. |
| 30 Download / progress | `30-Download-progress.png` | DRV-11, stored-byte progress, cooperative cancellation. |
| 31 Quota exceeded | `31-Quota-exceeded.png` | SYN-03, ERR-06, qualitative placement guidance. |
| 32 Rate limited | `32-Rate-limited.png` | SYN-04, ERR-06, numeric wait guidance without scheduled retry. |
| 33 Sync conflict | `33-Sync-conflict.png` | SYN-05, no invented resolution command. |
| 34 Minimum window / 1024x700 | `34-Minimum-window-1024x700.png` | SYS-08, responsive shell and preserved core columns. |
| 54 Search / no matches | `54-Search-no-matches.png` | DRV-03, empty search state and clear action. |

### 05 — Accounts & providers

| Frame | PNG | Covers |
| --- | --- | --- |
| 35 Accounts / overview | `35-Accounts-overview.png` | ACC-01/06/07/08, SYN-06, role and health caveats. |
| 36 Reconnect account | `36-Reconnect-account.png` | ACC-03, identity match scoped to locked repair, split-file availability. |
| 37 Disconnect account / confirmation | `37-Disconnect-account-confirmation.png` | ACC-04, partial-failure and no part migration. |
| 38 Remove account / confirmation | `38-Remove-account-confirmation.png` | ACC-05, secondary migration, late-failure risk, typed email. |
| 39 Master account / high-risk removal | `39-Master-account-high-risk-removal.png` | ACC-05/09, supported command with unverified-target warning. |
| 40 Master account missing | `40-Master-account-missing.png` | ACC-09, no automatic failover, reconnect path, high-risk removal copy. |
| 41 Account / auth expired | `41-Account-auth-expired.png` | ACC-11, ERR-06, Active record with unusable credentials. |

### 06 — Transfers & activity

| Frame | PNG | Covers |
| --- | --- | --- |
| 42 Activity / overview | `42-Activity-overview.png` | OPS-01, authoritative summaries and visible Cancel/View details routes. |
| 43 Activity / failed operation | `43-Activity-failed-operation.png` | OPS-05, ERR-06, human message plus separate diagnostic context. |
| 44 Cancel operation | `44-Cancel-operation.png` | OPS-03, cooperative cancellation and partial-commit warning. |
| 45 Activity / empty | `45-Activity-empty.png` | OPS-01, in-memory registry limitation. |

### 07 — Settings & errors

| Frame | PNG | Covers |
| --- | --- | --- |
| 46 Settings | `46-Settings.png` | CFG-01/03/04/06, actionable encryption default, config paths, local metadata caveat. |
| 47 Google Drive not configured | `47-Google-Drive-not-configured.png` | ACC-10, ERR-01, secret-safe setup guidance. |
| 48 Fatal startup error | `48-Fatal-startup-error.png` | SYS-06, ERR-01, diagnostics and next action. |
| 49 Error catalog / app and UI | `49-Error-catalog-app-and-UI.png` | **Reference only:** ERR-01–05/09–11. |
| 50 Error catalog / provider and protocol | `50-Error-catalog-provider-and-protocol.png` | **Reference only:** ERR-06/08. |
| 51 Error catalog / engine namespaces | `51-Error-catalog-engine-namespaces.png` | **Reference only:** ERR-07. |
| 52 Sync state contract coverage | `52-Sync-state-contract-coverage.png` | **Reference only:** emitted versus declared-only states. |
| 53 Dark theme / drive proof | `53-Dark-theme-drive-proof.png` | **Reference only:** semantic dark-token proof. |

## Safety and honesty decisions

- No manual **Lock**, **Open**, **Repair**, **generic Retry command**, **Pause/Resume**, **Offline toggle**, **Backup health**, or **appearance toggle** is drawn.
- Recovery status says **copies present**, not verified.
- Master removal is supported by the backend and shown as a high-risk command. The confirmation names the unverified target copy, no file-part migration, and late failure risk.
- Recovery confirmation says previous lookup IDs are deleted during confirmation and deletion can be partial on failure. Creation/rotation use `Done` acknowledgment only.
- Delete says Unifs requests permanent provider deletion and warns it may be incomplete; there is no recycle bin.
- Multi-file upload failure says earlier files may already be present and disables rerun until Refresh succeeds.
- Cancellation says “requested” and appears only for upload/download and the OAuth waiting workflow.
- Plain-file and local-metadata exposure are stated directly.
- No file timestamps, rich search filters, in-app preview, file replacement, vault import/export or recycle bin are invented.

## Open questions and gates

See `open-questions.md`. Highest-impact items:

1. W0h backend contract for pending recovery handoff, resume, or rollback.
2. Master-removal target-content verification is a release gate.
3. Keyring persistence failure is silent and not exposed by the protocol.
4. Permission-denied provider deletion can be treated as success downstream.
5. Recovery status counts names, not usable/current copies.
6. Rotation source deletes old snapshots, contradicting older known-issue wording.
7. No repair/clear-flag, conflict-resolution, backup-health surface or file replacement command.
8. `Polling`, `Committing` and `Offline` are declared but not emitted.
9. No password policy, timestamp DTO, appearance setting or password-at-launch setter exists.

## Verification

- The previous Vault Ledger package is archived intact at `design/vault-ledger/`.
- Active FigCraft document is saved at `design/unifs-desktop.figcraft` with 8 pages, 67 frames and 47 semantic variables.
- 67 PNG files are exported in `design/exports/` and match this frame index.
- Terrazzo applies token-bound color and font roles, zero-radius geometry, square controls, 2 px ink rules, hard-offset request cards/dialogs, rust selection and a derived dark theme.
- The token CSS names production Syne/Onest/JetBrains Mono targets. Exported previews use local stand-in faces until the static binary assets are bundled in W1a; metrics must be revalidated against the real binary.
- Warning foregrounds and enabled control boundaries were corrected to meet contrast targets in the token export.
- No builds, tests, formatters or state-changing git commands were run. All writes are confined to `design/`.

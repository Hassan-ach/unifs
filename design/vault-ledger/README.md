# Unifs desktop design

Fresh high-fidelity desktop design for Unifs, built in FigCraft from the current Rust behavior. The existing `unifs-ui-gpui` layout, screens and styling were not used as a reference.

## Deliverables

- `unifs-desktop.figcraft` — native FigCraft file, 8 pages, 66 frames, 45 semantic variables.
- `exports/*.png` — 66 PNG exports at 2× resolution.
- `feature-inventory.md` — 80 code-cited feature, state, error and limitation checklist rows, each mapped to designed coverage.
- `design-rationale.md` — visual direction and Hallmark translation.
- `open-questions.md` — unresolved behavior, safety and contract questions.
- `figcraft-tool-notes.md` — MCP surface and construction conventions used.

## Direction

**Vault ledger.** A light, cool mineral workspace with one deep evergreen accent. The file list is the primary object; accounts, activity, security and settings remain stable secondary destinations. Security reads as state, not alarm. The derived dark theme uses the same semantic roles rather than an inverted palette.

The shell is `TitleBar + Sidebar + resizable Content + StatusBar`. File work is compact and column-aligned; onboarding and destructive decisions use comfortable forms and dialogs. Every screen was rendered through FigCraft after construction and checked for alignment, hierarchy, overflow, contrast and state honesty.

## gpui-kit mapping

| Design surface | gpui-kit implementation path | Notes |
| --- | --- | --- |
| Window shell | `TitleBar`, `Sidebar`, `Resizable`, `StatusBar` | Application composition; not a single kit component. |
| Primary/secondary/quiet/danger actions | `Button`, `ButtonGroup`, `DropdownButton` | One filled primary per decision area. |
| Fields and password entry | `Input` + retained `InputState`, `Form`, `Field` | Mask secrets; no password-strength policy is invented. |
| Choices | `RadioGroup`/`Radio`, `Checkbox`, `Switch`, `Select` | Radio for encryption mode; Switch only where an immediate setter exists. |
| File list | `DataTable` or `List` delegate | Custom row presentation, kit-owned scrolling/selection/keyboard behavior. |
| Accounts and operations | `List`/`DataTable` delegates | Stable domain IDs, aligned metadata lanes. |
| Status and classification | `Badge`, `Icon`, `Marker` | Text plus icon; color is never the only signal. |
| Feedback | `Alert`, `Spinner`, `Skeleton`, `Progress`, `Notification` | Inline alerts for current-task problems; notifications only for asynchronous status. |
| Overlays | `Dialog`, `AlertDialog`, `Sheet`, `Popover`, `Menu`, `Command` | Escape dismisses; focus returns to trigger. |
| File detail | `DescriptionList`, `TextView`, `img` | Uses `GetFile` and `GetThumbnail`; no unsupported preview editor. |
| Recovery keys | `TextView` + `Clipboard` + application layout | Full-width 12 px monospace rows with labeled Copy; copy-all is an application command. |
| Error catalogs | Application catalog over `ErrorDto` | Specific code → namespace → kind fallback. |
| Theme | `cx.theme()` semantic tokens + rem scale | Raw palette values exist only in the theme/token layer. |

## Pinned gpui-kit 0.11.0 seams

Verified against the pinned `gpui-kit = =0.11.0` facade and its `gpui-component = 0.11.0` re-export.

| Need | Exact Rust path | Verified constructor or method shape |
| --- | --- | --- |
| Buttons | `gpui_kit::component::button::{Button, ButtonGroup, DropdownButton}` | `Button::new("save").label("Save").primary()` |
| Retained text/password fields | `gpui_kit::component::input::{Input, InputState}` | `Input::new(&Entity<InputState>)`; retain the `InputState` entity and subscription |
| Form layout | `gpui_kit::component::form::{Form, Field}` | `Form::new().child(Field::new().label("Name").child(input))` |
| Choice controls | `gpui_kit::component::radio::{Radio, RadioGroup}`; `checkbox::Checkbox`; `switch::Switch`; `select::{Select, SelectState}` | Controlled `checked` / `selected_index` values with `on_change` callbacks |
| File table | `gpui_kit::component::table::{DataTable, TableState, TableDelegate}` | `DataTable::new(&Entity<TableState<D>>)`; `D: TableDelegate` |
| Account/activity lists | `gpui_kit::component::list::{List, ListState, ListDelegate}`; `tree::{Tree, TreeState}` | Application delegate supplies stable domain IDs and row content |
| Shell | `gpui_kit::component::{TitleBar, WindowExt}`; `sidebar::Sidebar`; `status_bar::StatusBar`; `resizable::{h_resizable, v_resizable, ResizableState}` | Compose regions; persist resizable split state in the application model |
| Overlays | `gpui_kit::component::WindowExt`; `dialog::Dialog`; `sheet::Sheet` | `window.open_dialog(cx, build)`, `window.open_alert_dialog(cx, build)`, `window.open_sheet(cx, build)` |
| Notifications | `gpui_kit::component::WindowExt`; `notification::Notification` | `window.push_notification(note, cx)` |
| Status and icons | `gpui_kit::component::badge::Badge`; `gpui_kit::{Icon, IconName}` | `Badge` for short state; `Icon` supplements a visible text label |
| Progress/loading | `gpui_kit::component::progress::{Progress, ProgressCircle}`; `spinner::Spinner`; `skeleton::Skeleton` | Use determinate progress only when a total is known |
| Detail metadata | `gpui_kit::component::description_list::DescriptionList`; `text::TextView` | `DescriptionList::new().child(...)`; `TextView::markdown(id, text)` |
| Clipboard | `gpui_kit::component::clipboard::Clipboard` | Application command copies the full key text; never log it |
| Theme and scale | `gpui_kit::component::theme::Theme` via `cx.theme()` | `cx.theme().spacing_tokens()` plus rem helpers such as `p_4()`, `gap_2()`, `text_sm()` |

## Custom (non-kit) work to implement

These are application compositions or product-policy additions, not forks of gpui-kit:

1. **Unifs shell and responsive minimum-window layout** around kit `TitleBar`, `Sidebar`, `Resizable` and `StatusBar`.
2. **FileRow, AccountRow, TransferRow and ErrorRow delegates/presentations** with stable columns and domain identity.
3. **Full-width recovery-key rows and copy-all command** using 12 px monospace text, labeled Copy actions and kit clipboard primitives.
4. **Typed-email account-removal confirmation** and the **Master-removal release block**. The backend currently permits Master removal; the block is a proposed safety policy until target verification and file-part handling are hardened.
5. **Improved provider/auth/quota, flagged-file, Master-missing and stale-key error copy** in the catalogs. The current UI catalog uses generic or unavailable recovery wording in several places; the design proposes specific, honest next actions.
6. **Dark-theme semantic token extension** for implementation validation. There is no product appearance setting yet.
7. **Cooperative-cancellation copy and local wait guidance** for rate limits. The backend does not forcefully abort in-flight provider calls or honor calculated retry delays.
8. **Search empty-state and prefix-token helper copy**. Protocol search exposes text and limit only; no filter UI is designed.
9. **Local metadata security note** explaining that SQLite and thumbnail cache are not encrypted, while provider file bytes depend on file mode.

## Frame index and feature coverage

Frame numbers are stable design labels, not a strict sequence. Every listed frame has a matching 2× PNG in `exports/`.

### 00 — Cover & direction

| Frame | PNG | Covers |
| --- | --- | --- |
| 00 Cover & Direction | `00-Cover-Direction.png` | Design thesis, deliverables, page index. |

### 01 — Design system

| Frame | PNG | Covers |
| --- | --- | --- |
| Icon library / Lucide | `01-Icon-library-Lucide.png` | One 16 px outline family mapped to `Icon`/`IconName`. |
| Component library / gpui-kit mappings | `01-Component-library-gpui-kit-mappings.png` | Buttons, badges, input, search, nav item, section header, inline alert. |
| Data components / rows and utilities | `01-Data-components-rows-and-utilities.png` | File/account/transfer rows, empty state, recovery-key row, progress. |
| Shell/Default | `01-Shell-Default.png` | Title bar, persistent sidebar, content region, status bar. |
| Design tokens / type / spacing / mapping | `01-Design-tokens-type-spacing-mapping.png` | Light/dark palette, type roles, spacing, radii, controls, kit mapping. |
| Overlay components / dialogs and notifications | `01-Overlay-components-dialogs-and-notifications.png` | Default and destructive dialog surfaces. |
| Selection controls / radio checkbox switch | `01-Selection-controls-radio-checkbox-switch.png` | Radio, checkbox and switch compositions. |
| ErrorRow/Default | `01-ErrorRow-Default.png` | Dense error-catalog row used by all catalog frames. |
| RecoveryKeyRow/Default | `01-RecoveryKeyRow-Default.png` | Full-width 12 px monospace key row with labeled Copy action. |

### 02 — Onboarding / first run

| Frame | PNG | Covers |
| --- | --- | --- |
| 01 Welcome / no vault | `01-Welcome-no-vault.png` | SYS-01, ACC-02, VLT-01, first-account Master rule. |
| 02 Locked vault / wrong password | `02-Locked-vault-wrong-password.png` | SYS-02/04/05, VLT-04, recovery-copy presence, account repair. |
| 03 Recovery unlock | `03-Recovery-unlock.png` | VLT-05, accepted recovery text, new password, replacement keys. |
| 04 Connect account | `04-Connect-account.png` | ACC-02/06, OAuth scope and storage boundaries. |
| 05 OAuth waiting | `05-OAuth-waiting.png` | ACC-02/11, browser callback, five-minute timeout, no false success. |
| 06 Create vault | `06-Create-vault.png` | VLT-01, encryption default, plain/encrypted honesty. |
| 07 Creating vault | `07-Creating-vault.png` | VLT-02, indeterminate work, no unsafe cancel. |
| 08 Recovery keys | `08-Recovery-keys.png` | VLT-03/09, five independent keys, confirmation gate. |
| 09 OAuth cancelled / failed | `09-OAuth-cancelled-failed.png` | ACC-11, ERR-06, retry/back path. |
| 10 Vault creation / failed | `10-Vault-creation-failed.png` | VLT-08, ERR-02, best-effort cleanup warning. |
| 11 Recovery unlock / key rejected | `11-Recovery-unlock-key-rejected.png` | VLT-05/06, invalid-key message, disabled password fields. |

### 03 — Vault & security

| Frame | PNG | Covers |
| --- | --- | --- |
| 10 Security overview | `10-Security-overview.png` | SEC-05, VLT-07, recovery “present” not “verified”, local metadata note. |
| 11 Change password | `11-Change-password.png` | SEC-01, no invented strength policy, unchanged keys/recovery. |
| 12 Regenerate recovery keys / warning | `12-Regenerate-recovery-keys-warning.png` | SEC-02/06, old keys valid until confirmation. |
| 13 Replacement recovery keys | `13-Replacement-recovery-keys.png` | SEC-02, five replacement keys, destructive confirmation boundary. |
| 14 Rotate vault key / warning | `14-Rotate-vault-key-warning.png` | SEC-03/04/06, File Keys unchanged, old metadata history removed. |
| 15 Rotation progress | `15-Rotation-progress.png` | SEC-03, OPS-02, no cancel once underway. |
| 16 Sync paused for rotation | `16-Sync-paused-for-rotation.png` | SYN-01/05, local reads available, metadata commits wait. |

### 04 — Drive / files

| Frame | PNG | Covers |
| --- | --- | --- |
| 17 Drive / populated | `17-Drive-populated.png` | DRV-01/02/12, ACC-08, encryption/status/parts, flagged row. |
| 18 Drive / empty | `18-Drive-empty.png` | DRV-01, useful empty state and next actions. |
| 19 Drive / loading | `19-Drive-loading.png` | DRV-01, skeleton lanes, disabled actions. |
| 20 Search / results | `20-Search-results.png` | DRV-03, prefix-token behavior and default limit. |
| 21 File detail | `21-File-detail.png` | DRV-02/04/05/15, MIME/key/hash/media, no date column. |
| 22 File detail / flagged | `22-File-detail-flagged.png` | DRV-13/14, integrity reason, no repair claim. |
| 23 Create folder | `23-Create-folder.png` | DRV-06, virtual folder semantics. |
| 24 Rename | `24-Rename.png` | DRV-07, sibling uniqueness and root protection. |
| 25 Move | `25-Move.png` | DRV-08, destination select and invalid-move rules. |
| 26 Delete / confirmation | `26-Delete-confirmation.png` | DRV-09, permanent deletion, no recycle bin. |
| 27 Upload files | `27-Upload-files.png` | DRV-10, SYN-07, sequential files, encryption override, no replacement. |
| 28 Upload / progress | `28-Upload-progress.png` | DRV-10, OPS-01/02/03, cooperative cancellation. |
| 29 Upload / partial failure | `29-Upload-partial-failure.png` | OPS-05, earlier files may exist, refresh-before-retry. |
| 30 Download / progress | `30-Download-progress.png` | DRV-11, stored-byte progress, temp-file and overwrite honesty. |
| 31 Quota exceeded | `31-Quota-exceeded.png` | SYN-03, ERR-06, placement and account options. |
| 32 Rate limited | `32-Rate-limited.png` | SYN-04, ERR-06, numeric retry-after guidance. |
| 33 Sync conflict | `33-Sync-conflict.png` | SYN-05, no invented resolution command. |
| 34 Minimum window / 1024x700 | `34-Minimum-window-1024x700.png` | SYS-08, responsive shell and preserved core columns. |
| 54 Search / no matches | `54-Search-no-matches.png` | DRV-03, empty search state and clear action. |

### 05 — Accounts & providers

| Frame | PNG | Covers |
| --- | --- | --- |
| 35 Accounts / overview | `35-Accounts-overview.png` | ACC-01/06/07/08, SYN-06, role and health caveats. |
| 36 Reconnect account | `36-Reconnect-account.png` | ACC-03, identity match and split-file availability. |
| 37 Disconnect account / confirmation | `37-Disconnect-account-confirmation.png` | ACC-04, credential removal and no part migration. |
| 38 Remove account / confirmation | `38-Remove-account-confirmation.png` | ACC-05, secondary migration and typed-email confirmation. |
| 39 Master account / removal blocked | `39-Master-account-removal-blocked.png` | ACC-05/09, proposed release safety block. |
| 40 Master account missing | `40-Master-account-missing.png` | ACC-09, no automatic failover, reconnect path. |
| 41 Account / auth expired | `41-Account-auth-expired.png` | ACC-11, ERR-06, Active record with unusable credentials. |

### 06 — Transfers & activity

| Frame | PNG | Covers |
| --- | --- | --- |
| 42 Activity / overview | `42-Activity-overview.png` | OPS-01, Pending/Running/Completed/Failed/Cancelled. |
| 43 Activity / failed operation | `43-Activity-failed-operation.png` | OPS-05, ERR-06, human message plus diagnostic context. |
| 44 Cancel operation | `44-Cancel-operation.png` | OPS-03, cooperative cancellation and partial-commit warning. |
| 45 Activity / empty | `45-Activity-empty.png` | OPS-01, in-memory registry limitation. |

### 07 — Settings & errors

| Frame | PNG | Covers |
| --- | --- | --- |
| 46 Settings | `46-Settings.png` | CFG-01/02/03/04/06, config paths and read-only policy notes. |
| 47 Google Drive not configured | `47-Google-Drive-not-configured.png` | ACC-10, ERR-01, secret-safe setup guidance. |
| 48 Fatal startup error | `48-Fatal-startup-error.png` | SYS-06, ERR-01, diagnostics and next action. |
| 49 Error catalog / app and UI | `49-Error-catalog-app-and-UI.png` | ERR-01–05/09–11, all direct app and UI codes. |
| 50 Error catalog / provider and protocol | `50-Error-catalog-provider-and-protocol.png` | ERR-06/08, provider contract and bus errors. |
| 51 Error catalog / engine namespaces | `51-Error-catalog-engine-namespaces.png` | ERR-07, namespace fallback coverage. |
| 52 Sync state contract coverage | `52-Sync-state-contract-coverage.png` | SYN-01, emitted versus declared-only states. |
| 53 Dark theme / drive proof | `53-Dark-theme-drive-proof.png` | Semantic dark-token validation; not a product toggle. |

## Safety and honesty decisions

- No manual **Lock**, **Open**, **Repair**, **Retry command**, **Pause/Resume**, **Offline toggle**, **Backup health**, or **appearance toggle** is drawn because the bus does not expose those capabilities.
- Recovery status says **copies present**, not verified; the backend counts lookup names without opening every copy.
- Master removal is shown as blocked in the design until target-copy verification and file-part handling are hardened. The backend currently allows it.
- Delete, key rotation, recovery regeneration and account removal name the object and consequence. Delete copy says Unifs requests permanent provider deletion and warns it may be incomplete; there is no recycle bin. Typed-email confirmation is proposed for account removal.
- Multi-file upload failure says earlier files may already be present and asks the user to refresh before retrying.
- Cancellation says “requested” and explains that the current provider request may finish.
- Plain-file and local-metadata exposure are stated directly; the design does not imply the whole device or local index is encrypted.
- No file timestamps, rich search filters, in-app preview, file replacement, vault import/export or recycle bin are invented.

## Open questions

See `open-questions.md` for the full evidence-backed list. Highest-impact items:

1. No explicit lock command or production `VaultLocked` emitter.
2. Master removal moves vault/recovery metadata but not file data, and target verification is weak.
3. Recovery status counts names, not usable/current copies.
4. Keyring persistence failure is silent.
5. Permission-denied provider deletion can be treated as success downstream.
6. Rotation source deletes old snapshots, contradicting the older known-issue wording.
7. No repair/clear-flag, conflict-resolution, durable-recovery UI, backup-health surface or file replacement command.
8. `Polling`, `Committing` and `Offline` are declared but not emitted.
9. No password policy, timestamp DTO, appearance setting or password-at-launch setter exists.

## Verification

- FigCraft document saved at `design/unifs-desktop.figcraft`; final inspection reports 8 pages and no unsaved changes.
- 66 PNG files verified present in `design/exports/`.
- Every product frame was screenshot-checked through the FigCraft MCP during construction; design-system and catalog frames were also rendered and reviewed.
- A fresh-context visual review found 18 initial issues; the fix pass added a full-width recovery-key row, re-exported all 66 frames, and the final confirmation reported no remaining concrete defects.
- A follow-up density pass tightened file/account/activity/security/settings/detail spacing, shortened the reconnect and upload panels, and fixed four onboarding title/body overlaps, one table-header collision, two dialog input/action collisions, and one clipped design-system dialog. Automated geometry checks found no remaining text-text overlaps, control overlaps, or out-of-frame content across all 66 frames.
- Independent delivery evaluation scored the package 4.6/5; both cited documentation gaps were fixed by regenerating all 80 frame references and adding pinned gpui-kit module paths/signatures.
- No builds, tests, formatters or state-changing git commands were run. All writes are confined to `design/`.

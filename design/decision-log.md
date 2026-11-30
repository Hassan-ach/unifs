# Implementation decision log

Decisions taken while implementing the GPUI plan, recorded for later review.
Each entry names the unit, the conflict or gap, the decision, and the evidence.

## 2026-11-30 — W0h recovery acknowledgment

**Conflict:** create/rotate clear old recovery copies before the user sees the
new keys, but the plan needed a local "not acknowledged" state and a way for
`Done` to clear it without a confirmation journal.

**Decision:**
- Backend state lives in SQLite (`SCHEMA_V3`, table `recovery_ack`, one row per
  vault), exposed as `RecoveryStatusReport.acknowledged`.
- Add a new bus command `AcknowledgeRecoveryKeys` and result
  `RecoveryKeysAcknowledged`. `Done` on the create/rotate handoff sends it;
  confirmation of a pending replacement keeps `ConfirmRecoveryKeysSaved`.
- Rationale: reusing `ConfirmRecoveryKeysSaved` for create/rotate would change
  its semantics and break the pending-journal check; a separate command keeps
  both flows explicit.
- Rotation rollback remains out of scope; its remedy is Regenerate. Pending
  `RecoverySetReplacement` still rolls back on restart.

**Evidence:** `crates/db/src/schema.rs`, `crates/protocol/src/{command,result}.rs`,
`crates/app/src/vault_create.rs`, `vault_rotation.rs`, `vault_recovery.rs`.

## 2026-11-30 — W0d scope

**Conflict:** the plan wanted every async reply keyed by generation and
session/workflow identity, but each query type has a different owner.

**Decision:** one `data_generation` on `Workspace`, incremented whenever the
session or launch changes (boot reload, overflow recovery, lock/unlock). Every
query task captures it and discards replies from an older generation. Folder
and search additionally keep their own `files_generation` for navigation
races. Task handles are pruned to a bounded number.

## 2026-11-30 — W0g restore removal

**Decision:** remove `Restore existing data` rather than rebuild a second
unlock entry point. A fresh device with an existing vault reaches password
unlock and the recovery-key form from the normal locked surface; a regression
test proves it.

## 2026-11-30 — W0e selection identity

**Decision:** `Files.selected` stores a `NodeId`, not a row index. A refresh
keeps the selection when the node is still present and clears it otherwise.
Regression test reverses the listing after selecting.

## 2026-11-30 — W0i failed delete

**Decision:** `Intent::Delete` carries the `NodeId`. A failed delete keeps that
id in `Files.incomplete_delete` and renders an explicit "may be incomplete"
warning; a successful delete clears it. No invented resume action.

## 2026-11-30 — W0f files retry

**Decision:** the files error state offers Retry, which reloads the current
folder or reruns the active search. OAuth-cancel remains unimplemented because
the backend cancel path is transfer-only; recorded as a limitation rather than
inventing a command.

## 2026-11-30 — W9 Activity source

**Decision:** Activity queries `GetOperations` as part of the workspace load and
renders `OperationSummary` rows. Local UI records remain only for failure text
and cancel eligibility; they are not the source of truth. If the authoritative
list is empty, local session rows are shown so in-flight work is visible before
the next poll.

## 2026-11-30 — W0h Done command

**Decision:** added `AcknowledgeRecoveryKeys` / `RecoveryKeysAcknowledged`
rather than overloading `ConfirmRecoveryKeysSaved`. Create and rotation use the
acknowledgment handoff (`Done`); recovery unlock and regeneration keep the
confirmation handoff. `recovery_ack` exists in both cloud and local schemas,
with an additive local migration for existing databases.

## 2026-11-30 — W1b theme controller

**Decision:** `theme.rs` owns the full light and dark palettes from
`design/terrazzo-tokens.css`, the semantic role mapping, zero radii, and the
body/mono families. `ThemeController::apply` switches mode first and writes the
palette in a second update. Warning, text, status and control-boundary contrast
are test assertions. `state/ui_state.rs` owns theme mode, layout profile and the
active destination; it is a root-owned value, not an entity of its own.

## 2026-11-30 — W1d startup outcome

**Decision:** `run_with_outcome` reports `Started` or `Fatal { code, kind }`
once, before the loop returns; desktop records it and exits nonzero after
normal cleanup. `run` keeps the old signature. A failed main window falls back
to the shared `FatalSurface`; if that also fails the app logs, quits and
reports. Desktop maps `AppError` code and kind through the catalog and no
longer prints the data path.

## 2026-11-30 — W2a close policy

**Decision:** native close, the Quit action and the Linux title-bar close call
`request_close`. Active side-effecting operations and unsaved recovery keys
open a non-dismissible warning with Keep working and Close anyway. One
`drop_ui_key_copies` path clears recovery keys, create/unlock/security forms,
and the unlock password on close, Done, confirmation and lock. Headless tests
cannot show native window controls, so the title-bar button itself is exercised
manually; the handler is wired to the same policy.

## 2026-11-30 — W2b shell composition

**Decision:** the workspace renders `TitleBar + Sidebar + content + StatusBar`
with kit `TitleBar::window_options`. `UiState` is now the single owner of the
active destination (moved from `shell/destination.rs`), theme mode and layout
profile; the shell reads it instead of keeping a second destination field.

## 2026-11-30 — W5 upload preparation

**Decision:** a picked upload batch opens a preparation form before any
command is sent. It shows the file count and total size from the injected
`FileMetadata` port and offers a controlled encryption override (vault default,
encrypt, or plain) because `UploadFiles` already accepts `encryption`. Desktop
implements the port with `std::fs::metadata`; tests use `FakeMetadata`.

**Decision:** create/rename/move keep the FormField layout but have no
per-operation encryption override: `CreateFolder`, `Rename` and `Move` in the
v1 protocol carry no encryption field. Adding one is a protocol change and
needs separate approval.

**Decision:** the delete AlertDialog now says Unifs uses no recycle bin, the
provider may retain a copy, and deletion cannot be undone. The dialog already
used a danger confirm.

## 2026-11-30 — W7 Security failure and acknowledgment copy

**Decision:** a non-password ChangePassword failure after submission shows only
the approved copy, "Password change may have succeeded. Try your new password
first, then your old one.", and clears the form. No generic Retry and no
backend state are introduced. `InvalidPassword` stays a field error.

**Decision:** Security now renders the W0h acknowledged flag: full recovery
copies with `acknowledged = false` show a warning that the keys are not
acknowledged on this device and that regeneration is the remedy. Missing copies
remain a separate condition.

**Decision:** the rotation warning states that local metadata is re-encrypted,
file keys do not change, and old snapshots remain readable with the old key.
`KNOWN_ISSUES.md` already records the same accepted limitation.

## 2026-11-30 — W8 Accounts

**Decision:** account row callbacks capture the full `AccountSummary`; they no
longer look the account up by row index, so a reordered list cannot act on the
wrong account. Reconnect opens a dialog naming the scoped account identity.

**Decision:** removal is an inline typed confirmation, not an AlertDialog. The
user types the exact display identifier; a mismatch keeps the account and shows
an error, and the panel is reused on the interrupted-onboarding surface. Master
removal is allowed with a high-risk warning that it removes the vault entry
point for every device.

## 2026-11-30 — W9 operation details and cancellation

**Decision:** Activity rows show View details, which opens the authoritative
fields by `RequestId` (kind, state, progress, retained failure). Cancel is
enabled for an active upload/download even when no local UI record exists,
because the authoritative list is the source of truth. A failed cancel keeps
the catalog message in Activity instead of discarding it; a successful cancel
marks the authoritative row Cancelled.

## 2026-11-30 — W10 settings and errors

**Decision:** Settings uses two radios for the encryption default plus an
explicit Save that stays disabled until the draft differs from the loaded
snapshot. Save is the only submission; switching a radio is presentation
memory in `settings_draft`.

**Decision:** Settings shows the injected environment paths and a Copy control
per path, plus the Google Drive configured flag. When no `EnvironmentInfo` is
provided it says so instead of inventing paths.

**Decision:** a shared `ErrorRow` renders the message, stable code and exact
`ErrorKind` name with one optional action; the boot failure surface uses it.
W10 is recorded as **UI-complete**, not a release candidate; keyring and
provider-delete release gates remain outside this plan.

## 2026-11-30 — W6, W6b and W11 verification

**W6/W6b:** onboarding, vault creation, unlock and recovery unlock already
match the plan: acknowledgment-only handoff after create/rotation,
confirmation-only after recovery unlock/regeneration, a visible connect wait
state, catalog failures that re-enable the action, and no password-at-launch or
strength policy. Existing boot tests cover first use, interrupted onboarding,
wrong password, invalid recovery key, recovery-key password mismatch and the
replacement-key handoff; no new behavior was needed.

**W11 headless checks:** window defaults are 1280×800 with a 1024×700 minimum;
layout tokens pass at 16 and 18 rem and still fit the detail pane at both
window sizes; the full palette applies in light and dark with the required
contrast ratios; focus rings stay enabled; `cargo fmt`, clippy, the full test
suite, `cargo deny` and the dependency-rule script are green.

**Font environment:** `fc-list | grep -Ei 'Syne|Onest|JetBrains Mono'` returns
nothing on this machine, so no system copy can mask a missing bundled face.
The real-binary weight check and screenshots remain on the W4b manual
checklist because headless tests do not render system fonts.

**W10 status:** UI-complete, not a release candidate. Keyring and
provider-delete release gates remain outside this plan.

## 2026-11-30 — W3 row ownership

**Decision:** FileRow stays table-delegate output because kit `DataTable` owns
row rendering and forking it is forbidden. AccountRow and OperationRow stay
view-owned rows with stable `AccountId`/`RequestId` ids, while `RegisterRow`
owns the shared ruled-row structure. Transfer progress and cancel remain in the
existing operation rows. This keeps one owner per kit surface and avoids a
second row implementation that could drift from the table.

## 2026-11-30 — W0f correction: OAuth connect cancellation

**Correction:** the earlier W0f note said OAuth cancellation was unimplemented
because the backend cancel path was transfer-only. That was wrong: every
command gets a `CancelFlag`, and `ConnectAccount` passes it into the provider
authorization. The real gap was UI-only.

**Decision:** the waiting surface that started a connect now offers Cancel
(first use, interrupted onboarding, and Accounts connect/reconnect). Cancelling
sends `CancelOperation` for that connect request, hides the control, and the
cancelled terminal clears the wait with the neutral copy "Connection cancelled.
Try again." instead of an error. Activity still offers Cancel only for
upload/download.

**Decision:** `authorize` now re-checks the cancel flag after the provider
returns and after account-info lookup, and both `connect_new` and `reconnect`
check it immediately after `authorize`, before storing credentials or
committing the account. This closes the window where a cancel landed after the
provider finished but before the account was stored. The regression test uses
a factory that raises the flag at the end of `authorize`.

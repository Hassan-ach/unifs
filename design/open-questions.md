# Open questions and gates

These are behavior, contract, and release decisions discovered while inventorying the code and tests. **Resolved decisions stay here with their outcome** so the design package and implementation plan cannot silently regress.

## Resolved decisions

1. **Recovery handoff after creation/rotation** is acknowledgment-only with `Done`. No `ConfirmRecoveryKeysSaved` is sent. Frames 08 and 16b, README, feature inventory and exports were corrected.
2. **Recovery unlock/regeneration** keeps the real confirmation gate. Frame 13 has no `Not yet`; confirmation is mandatory while the app runs.
3. **Master removal** remains available through `Command::RemoveAccount`. The design shows a high-risk confirmation, not a UI-only block. Backend target-content verification is a separate release gate.
4. **Fonts** use static instances derived from Syne, Onest and JetBrains Mono. Variable-only files cannot reliably select 400/500/700 on the pinned Linux/Apple text backends.
5. **Quota, OAuth and upload progress copy** was reduced to states the current protocol can honestly support. Adding exact numbers, OAuth milestones or aggregate batch bytes needs an approved contract/port change.
6. **Reconnect identity matching** applies only to locked repair. Unlocked reconnect may update stored identity and quota.
7. **Encryption choices** are a RadioGroup. Square visual treatment is Terrazzo styling, not checkbox semantics.
8. **Activity** uses authoritative `GetOperations`; retained local diagnostic context is keyed by `RequestId`.

## Contract gate: W0h recovery handoff lifecycle

**Status: approval required before implementation.**

After regeneration/recovery-unlock keys are shown but not confirmed:

- the backend persists a `RecoverySetReplacement` journal;
- another regeneration attempt fails with `app.operation.in_progress`;
- startup recovery skips this journal kind;
- the new keys are returned only once;
- rollback/resume are direct `UnifsApp` APIs, not bus commands.

The UI cannot honestly offer a restart path without protocol work. Choose one:

1. Add a bus-visible pending-handoff query and resume/rollback commands, with tests for restart before confirmation. **Recommendation.**
2. Expose a terminal failure state that preserves old-key usability and explicitly blocks further regeneration.
3. Accept restart-during-confirmation as an unresolved release blocker.

Until approved, the confirmation gate is non-dismissible while the app runs, failed confirmation retains the keys, and the design must not claim full recovery lifecycle coverage.

## Backend release gates outside the UI plan

1. **Master-removal target verification.** Existing objects with the same name and size are accepted without content comparison, then source vault/recovery objects are deleted. Add byte/digest verification and a same-size/different-content regression before calling removal release-safe.
2. **Silent keyring persistence failure.** `save_keys` swallows credential-store failure and keeps keys only in memory. Either expose the condition through the bus or explicitly accept volatile-only behavior with honest copy and a known-issue entry.
3. **Forbidden provider deletion can be treated as success.** Google Drive maps forbidden delete to not-found and storage treats that as successful. Add a backend fix or explicit acceptance; UI copy already says provider deletion may be incomplete.
4. **Old snapshot wording.** `KNOWN_ISSUES.md` still says old snapshots remain readable while rotation deletes old snapshots/change records. W7 corrects this documentation entry.

## Product limitations that remain deliberately unsupported

1. No runtime `VaultLocked` emitter or Lock command. Locked state is startup/policy state. Defensive UI handling of the declared event is still tested.
2. No Open File, preview, share, copy/duplicate/replace/restore or recycle-bin command. Download is the primary file action; no provider reveal.
3. No password policy or password-at-launch setter. Require confirmation match only.
4. No file timestamps in the UI DTO. Do not add a date column without a protocol change.
5. Flagged-file reasons are session-only. Say “current session”; a later successful download does not clear the flag.
6. Capacity can be unknown or stale; reservations are separate and usage is recorded, not live provider quota.
7. `Polling`, `Committing` and `Offline` are declared but not emitted. Frames 49–52 label them as contract-only reference states.
8. No repair/clear-flag, conflict-resolution, durable-recovery UI, backup-health surface or file replacement command.
9. No manual Pause/Resume, Offline toggle, generic Retry command, appearance setting or in-app config-warning center.
10. The local SQLite index and thumbnail cache are not encrypted; plain files expose contents to the provider.
11. Five recovery copies are key copies, not redundant vault copies. Losing the master account without a backup can make vault metadata unreachable.

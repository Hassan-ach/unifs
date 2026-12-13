# Open questions

These are behavior or contract gaps found while inventorying the code and tests. The design proceeds without inventing unsupported controls; each item names the current evidence and a recommendation.

1. **There is no explicit Lock Vault command or production lock event.** `VaultLocked` is declared (`crates/protocol/src/event.rs:63-70`) but has no production emitter, and `Command` has no lock variant (`crates/protocol/src/command.rs:10-29`). Locked state is a startup/policy state. **Recommendation:** no active Lock button; keep locked/unlocked state visible and show the unlock gate after restart when policy requires it.

2. **There is no Open File, preview, share, copy, duplicate, replace, restore or recycle-bin command.** The protocol supports download only (`crates/protocol/src/command.rs:21-28`); delete is permanent (`KNOWN_ISSUES.md:72`). **Recommendation:** primary file action is Download…; no double-click open or provider reveal.

3. **Master removal moves the vault, but not file data.** Removing the master copies vault/recovery objects and switches roles (`crates/app/src/master_move.rs:74-167`), but does not migrate data parts; removal can fail late if the master still owns parts (`crates/app/src/master_move.rs:54-70`; `crates/vault/src/state/apply.rs:77-82`). **Recommendation:** confirmation names the automatic vault move and warns that file parts must be moved/removed first; offer no separate “move master” flow.

4. **Account roles are deterministic, not user-assignable.** First connected account becomes Master, second Backup, later accounts Secondary (`crates/app/src/vault_create.rs:151-170,289-328`). Before vault creation, restart ordering can change which pending account becomes Master (`crates/app/src/state/mod.rs:348-365`). **Recommendation:** roles are read-only; onboarding copy should say the first connected account becomes Master.

5. **Flagged-file repair is not implemented.** The current catalog says “Re-upload it to repair it” (`crates/ui-gpui/src/catalog.rs:182-184`), but upload has no replace/repair semantics and duplicate sibling names conflict (`crates/vfs/src/mutation.rs:201-204`). A later successful download does not clear the flag (`crates/app/src/files/mod.rs:583-590,665-678`). **Recommendation:** no Re-upload action; show Download, Delete and an integrity explanation until a repair contract exists.

6. **Retry and partial-failure semantics are not first-class.** Multi-file upload commits files one at a time; a later failure returns only `Failed`, not the successful subset (`crates/app/src/files/mod.rs:335-476`). There is no Retry command (`crates/protocol/src/command.rs:10-29`). **Recommendation:** failure UI says earlier files may already be present and offers Refresh; any Try again action must resubmit the original user action with a new request ID and clearly rerun the batch.

7. **`password_at_launch` has no setter.** It is returned by `GetSettings` (`crates/protocol/src/dto.rs:112-116`; `crates/app/src/queries/mod.rs:356-364`) but has no command/config key and is listed as a UI gap (`KNOWN_ISSUES.md:76`). **Recommendation:** omit the control rather than draw a dead switch.

8. **Configuration warnings are stderr-only.** Parsing produces warnings (`crates/app/src/config_file.rs:96-188`), but the desktop does not put them on the bus (`KNOWN_ISSUES.md:76`). **Recommendation:** Settings can show the config path and “edited outside Unifs”; do not invent an in-app warning center.

9. **File timestamps exist in records but not in the UI DTO.** `NodeRecord` has timestamps (`crates/types/src/records/node.rs:35-36,127-128`), while `NodeSummary` does not (`crates/protocol/src/dto.rs:11-23`). **Recommendation:** no date column; adding one is a protocol change requiring approval.

10. **Flagged files and specific reasons are session-only.** The reason map is in memory (`crates/app/src/queries/mod.rs:17-27,51-60`; `crates/app/src/state/mod.rs:269-273`), while `Flagged` status persists. **Recommendation:** show current-session reason and refresh after restart; do not label it permanent history.

11. **OAuth cancellation/timeout needs product copy.** Consent denial/timeout maps to `provider.cancelled`; default timeout is 300,000 ms (`crates/provider-gdrive/tests/authorize_failures_and_display_fallback.rs:43-115`; `crates/oauth-kit/tests/timeout_and_cancel.rs:121-183`). **Recommendation:** waiting screen offers Cancel; no success claim until `AccountConnected` arrives.

12. **Capacity can be unknown or stale.** Account capacity is optional (`crates/protocol/src/dto.rs:25-34`), stats skip unknown totals and do not subtract reservations from available bytes (`crates/app/src/queries/mod.rs:324-354`), and usage refreshes on connect/reconnect rather than every query. **Recommendation:** show “Capacity unknown” where appropriate and label stats as recorded usage, not live provider quota.

13. **Recovery confirmation and post-rotation keys need exact copy.** Old and new recovery sets can both work until confirmation (`crates/app/src/vault_recovery.rs:174-279`); recovery unlock and rotation return five replacement keys (`crates/protocol/src/result.rs:31-50`). **Recommendation:** always show returned keys, state that old keys are invalidated only after confirmation, and state that losing password plus all keys is permanent.

14. **Search has no filter or user-facing limit control.** Protocol search exposes text and limit only (`crates/protocol/src/query.rs:16`); app default is 100 (`crates/app/src/queries/mod.rs:295-317`). DB behavior is case-insensitive prefix-token matching, not substring/boolean search (`crates/db/tests/micro_search.rs:57-149`). **Recommendation:** one search field, result count and no filter chips.

15. **Dark theme is a design-system proof, not yet a product setting.** The protocol has no appearance setting (`crates/protocol/src/dto.rs:112-116`). **Recommendation:** include semantic dark tokens and one dark screen for implementation validation, but no Settings toggle until product adds a setting.

16. **No password policy exists.** Empty and new-equals-current passwords are not rejected by app code (`crates/app/src/commands.rs:29-62`; `crates/crypto/src/envelope.rs:88-108`). **Recommendation:** require confirmation match only; do not invent strength rules or a strength meter.

17. **Cancellation is cooperative, not forceful.** Upload/download/delete/provider calls can continue after cancellation; vault/key flows can continue side effects (`crates/app/src/files/mod.rs:264-288,336-339`; `crates/app/src/vault_rotation.rs:140-146`; `crates/app/src/ops.rs:158-195`). **Recommendation:** use “Cancel requested” copy for upload/download, explain that the current provider request may finish, and do not show Cancel for delete or vault/key operations.

18. **Several sync states are declared but not emitted.** `Polling`, `Committing` and `Offline` exist in `SyncState` (`crates/protocol/src/dto.rs:201-209`) but production emitters found use only `Idle`, `PausedForRotation` and `Conflict` (`crates/app/src/sync_flow.rs:56-128`). Poll failures are log-only (`crates/app/src/sync_task.rs:35-39`). **Recommendation:** primary screens show only observed states; include a clearly annotated contract-state frame for the un-emitted values.

19. **Download overwrite policy is not explicit.** Backend renames over the destination according to platform semantics (`crates/app/src/files/mod.rs:684-686`; `crates/app/src/ports.rs:116-118`). **Recommendation:** native save dialog remains authoritative; if Unifs adds a preflight screen, it must warn before replacing an existing file.

20. **Maintenance and backup health have no bus/UX surface.** Interrupted recovery, orphan scan, backup-behind, password resume and rotation resume are direct APIs only (`crates/app/src/builder/mod.rs:292-388`). **Recommendation:** do not show “Backup verified”, “Recovering”, “Orphans found” or resume controls until those states are exposed.

21. **Master removal has a destructive verification gap.** Existing target objects with the same name/size are accepted without content comparison, then source Vault/Recovery objects are deleted (`crates/app/src/master_move.rs:22-25,64-71,118-159`). **Recommendation:** use a two-step confirmation with the account email typed exactly, and flag the flow as blocked for release until target content verification is hardened.

22. **Recovery status means “copy names present”, not “verified”.** Counting deduplicates lookup filenames without opening copies (`crates/app/src/vault_recovery.rs:27-46`), and confirmation checks existence only (`crates/app/src/vault_recovery.rs:246-255`). **Recommendation:** label the UI “5 copies present”; never use a Verified badge for recovery health.

23. **Keyring persistence failure is silent.** `save_keys` swallows store failure and keeps keys only in memory (`crates/app/src/state/mod.rs:675-689`). **Recommendation:** do not show “Key saved” or “You will stay unlocked” success copy; surface this as release-blocking product work.

24. **Rotation documentation and source disagree about old snapshots.** `KNOWN_ISSUES.md:62` says old snapshots remain readable, while rotation deletes old snapshots/change records (`crates/app/src/vault_rotation.rs:280-305`). **Recommendation:** source behavior wins; confirmation copy must say old metadata history is removed, and the known-issue entry needs correction.

25. **Permission-denied provider deletion can be treated as success.** Google Drive maps forbidden permanent delete to not-found and storage treats that as success (`crates/provider-gdrive/src/provider/mod.rs:353-358`; `crates/storage/src/delete.rs:67-79`). **Recommendation:** do not claim provider-side deletion is guaranteed; flag this as release-blocking honesty work.

26. **The local index is not encrypted.** SQLite stores names, identifiers, hashes and journal metadata; thumbnail cache files are plaintext (`crates/db/src/schema.rs:9-17,36-96`; `crates/app/src/commit.rs:60-68`). **Recommendation:** Security/Settings copy should distinguish encrypted provider file bytes from local metadata, without implying the whole device is encrypted.

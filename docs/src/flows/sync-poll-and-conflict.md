# Sync poll and conflict

The core polls the vault location in the background, applies new vault revisions in order, and rebuilds when the listing contradicts what it already applied. A local command uses the same winner rules to resolve a concurrent revision before its own record counts.

## Trigger

The builder spawns `sync_task::run` next to the command service. The loop reads `sync.poll_interval` (default 60000 ms, floor 50 ms), waits for the interval or shutdown, then runs on a blocking thread: under the `CoreState` lock it calls `sync_flow::prepare`, which returns nothing without a session or while a rebuild, rotation, Master move or migration holds background work. It releases the lock while `sync_flow::plan` lists and downloads objects, then reacquires it for `sync_flow::apply`.

`prepare` and `apply` take the same lock as the command worker, but `plan` runs without it. A command can therefore run between planning and applying; `apply` re-checks the vault id and discards a prepared rebuild when the vault changed.

`plan_poll` also computes a `next_poll_at` timestamp, but the loop ignores it and uses its own interval.

The applied log is memory state. A launch restore seeds it with the projection revision and an empty winner map; unlocking or rebuilding replaces it with the winners that the replay actually saw. Compaction prunes winner names at or below the live revision.

A conflict on the local side starts from any mutating command, not from the poll. The command commits its operations immediately and resolves the revision race during that commit.

```mermaid
flowchart TD
    A["Builder starts sync_task::run"] --> B["Wait poll_interval or shutdown"]
    B --> C["prepare under CoreState lock"]
    C --> D{"Session and no background work?"}
    D -->|"no"| B
    D -->|"yes"| E["plan without lock: list and download"]
    E --> F["A command may run here"]
    F --> G["apply under lock; re-check vault id"]
    G --> H["Backup maintenance pass"]
    H --> B
```

## Steps

A poll tick:

1. **app.** `prepare` returns `None` without a session or while background work is in progress. Otherwise it builds the vault store for the Master account, ensuring the vault and recovery locations exist. (`sync_flow::poll_once` exists only as a test helper that chains prepare, plan and apply.)

2. **app → provider-api.** `change_records` lists the vault location in pages of 1000 objects, up to 10000 pages, and keeps every name that parses as a change record. `snapshots` lists the same location again and sorts snapshots by revision, newest first.

3. **app → sync.** `rotation_phase` reads the open rotation from the in-memory vault state and the local device id, and `sync_flow` folds in the paused flag. `plan_poll` receives the applied log, the record candidates, the rotation observation, the current time, the poll interval and the newest snapshot revision, and returns an ordered action list.

4. **app → protocol.** `PauseForRotation` sets `sync_paused` and broadcasts `GlobalEvent::SyncStateChanged` with `PausedForRotation`; `ResumeAfterRotation` clears the flag and broadcasts `Idle`. Both carry the applied-through revision and the number of running mutations.

5. **app → provider-api.** In `plan`, for an `Apply { revision, name }` action, the app finds the candidate by name, downloads the object with the `vault.object_limit_bytes` cap, and decodes the container header.

6. **app → crypto → vault.** Still in `plan`, the header's key version selects a Vault Key from the keyring, and `decode_change_record` verifies the container type and binding, the key version, the vault id, and that the record revision matches its name. In `apply`, `VaultState::apply_change_record` applies the operations and rejects a record that is not exactly the next revision on the current base.

7. **app → db.** `apply_record` writes every operation of the record into the projection in one SQLite transaction, with a journal row per operation, then writes returned thumbnails through the filesystem port. Only after the database succeeds does it replace the session state.

8. **app → protocol.** The app records the revision and winner name in the applied log, stores the record revision, its `created_at` and the session's envelope revision in the sync state, and broadcasts `SyncStateChanged` with `Idle` and the new revision.

9. **app → vault → db.** For a `Rebuild` action, `plan` has already found a decrypting snapshot and downloaded the replay. In `apply`, the app loads the keyring and the session's envelope revision, calls `begin_rebind` to rebind credentials to the accounts in the snapshot, then `prepare_rebuild`: it consumes the downloaded replay (which stopped at the first missing or undecodable record), prepares the finished rebinds, saves the key blob and sync state, and calls `rebuild_with_sync_state` to replace the projection in one transaction.

10. **app → protocol.** The rebuild installs the new session and applied log, then `publish_rebuilt` broadcasts `VaultUnlocked`, `RecoveryStatusChanged` and `SyncStateChanged { Idle }`; a replay that stopped early gets an extra `SyncStateChanged { Conflict }` from `publish_rebuilt`. A `SnapshotAhead` rebuild that is applied gets a second `SyncStateChanged { Conflict }` from `apply`.

11. **app.** Any error in steps 2 to 10 ends the tick. `sync_task` logs `poll preparation failed` for a prepare error and `poll failed` for a plan or apply error, with the code and kind, broadcasts `SyncState::Offline`, and waits for the next interval. Earlier applies in the same tick may already have advanced the session and broadcast `SyncStateChanged { Idle }`. After the tick it runs the Backup maintenance pass.

### Race on a local commit

1. **app → sync.** `apply_contiguous_winners` applies every winner from the session revision plus one while the sequence is contiguous. After each winner it calls `rebase(pending_operations, winner, state_after_winner)`. A plan with any conflict stops the commit with `app.sync.rebase_conflict`.

2. **app → vault → crypto.** `prepare_change_record` builds the record: revision is the current revision plus one, base revision is the current revision, with the device id, the clock time and a four-byte random name suffix. The record is encoded and sealed under the session's Vault Key version and checked against `vault.decode_limit_bytes`.

3. **app → provider-api.** The record object is uploaded to the Master account's vault location.

4. **app → sync.** `verify_commit` compares the key version this session published with the key version of the newest snapshot. The check is skipped only when no envelope is listed; with an envelope and no snapshot the observed head equals the published head and the result is always `Current`. If the versions differ, the upload is deleted and re-encoded under the observed version. When that key is not in the keyring, the upload is deleted and the commit fails with `app.sync.stale_key`.

5. **app → sync.** `resolve_revision_race` takes the local candidate and a fresh listing and returns a `Won` or `Lost` decision; it has no side effects. `commit_ops` then applies the record on a win, or deletes the local object, downloads and applies the winner, and rebases the pending operations on a loss. If the plan is not mergeable the commit fails with `app.sync.rebase_conflict` after the winner has been applied; otherwise the loop retries at the winner's next revision.

### Winner for one revision

| Order | Key | Source |
| --- | --- | --- |
| 1 | Earliest provider `created_at` | Listing entry |
| 2 | Smaller four-byte name suffix | Change-record name |
| 3 | Smaller provider object id | Listing entry |

The record header's `created_at` is not used for ranking. The same listing gives the same winner on every device, whatever the page order.

A poll compares each winner name still in the applied log with the arriving winner for that revision. A different name means an earlier-created object appeared late, and the poll returns `Rebuild { LateWinner }`. A losing duplicate is never deleted by a rebuild; it simply keeps losing selection.

Compaction runs after a local commit, not after a poll. A device behind a compacted snapshot cannot apply the missing revisions and rebuilds instead.

Orphan scanning and `ProjectionPort` are not part of this loop. `UnifsApp::scan_orphans` is a separate manual call, and `sync::projection` has no implementation in the workspace.

```mermaid
flowchart TD
    A["prepare"] --> B["plan: list change records and snapshots"]
    B --> C["plan_poll"]
    C --> D{"PollAction"}
    D -->|"Apply"| E["Download and decode in plan; apply record; DB transaction; Idle"]
    D -->|"Rebuild"| F["Replay snapshot and records; rebuild projection"]
    D -->|"PauseForRotation"| G["sync_paused; PausedForRotation"]
    D -->|"ResumeAfterRotation"| H["Clear pause; Idle"]
    E --> I["Error ends tick: Offline; wait next interval"]
    F --> I
```

## Sequence diagram

The diagram shows one poll tick with its apply, rebuild and error branches, then the race resolution of a local commit.

```mermaid
sequenceDiagram
    participant UI as ui-cli
    participant Core as app
    participant Sync as sync
    participant Vault as vault
    participant DB as db
    participant Drive as provider-gdrive

    Core->>Drive: list change records and snapshots
    Core->>Sync: plan_poll(applied log, rotation, snapshot)
    alt Apply
        Sync-->>Core: Apply { revision, name }
        Core->>Vault: decode and apply the record
        Core->>DB: projection transaction
        Core-->>UI: SyncStateChanged { Idle }
    else Rebuild
        Sync-->>Core: Rebuild { LateWinner | SnapshotAhead }
        Core->>Vault: replay snapshot and records, rebuild DB
        Core-->>UI: Conflict (snapshot ahead)
    else provider or decode error
        Core->>Core: log "poll failed"
    end
    Core->>Sync: on a local commit: resolve race, rebase
    alt lost race with a rebase conflict
        Core-->>UI: Failed(app.sync.rebase_conflict)
    end
```

## Failure paths

| Failure | Effect | What the user sees |
| --- | --- | --- |
| Provider listing or download fails (`provider.*`) | The tick returns an error, `SyncState::Offline` is broadcast, the applied log and session stay unchanged, and the next tick repeats the same work. | A `Sync: Offline` event appears in the Operations Live activity. |
| The record's key version is not in the keyring (`crypto.*`) | Same as a provider failure; the record cannot be read until the key is available again. | Nothing immediate. |
| The record does not decode (`vault.*`, `vault.revision.*`) | Same; progress is blocked at that revision. | Nothing immediate; later revisions also wait, because a gap is never skipped. |
| A thumbnail write fails after the projection transaction (`app.file.write`) | The projection is at the new revision while the session state is one behind. The next tick's apply fails with `db.rebuild.record_sequence`. | No sync event marks the failure; later ticks keep failing at the same revision. An unlock or a restart repairs it; no `SnapshotAhead` rebuild triggers while the record is present. |
| The next revision is missing and a snapshot is ahead | `Rebuild { SnapshotAhead }` runs, then `Idle` and `Conflict`. | A `Sync: Conflict` event is emitted; the window reloads its data on `VaultUnlocked`. |
| An earlier-created duplicate appears for an applied revision | `Rebuild { LateWinner }` runs and replaces the projection. No conflict event unless the replay also stopped early. | A `Sync: Idle` event is emitted; changed names or nodes come from the new winner. |
| The rebuild fails, for example a missing snapshot or a database error | `rebind` is rolled back (credentials, key state) and the tick fails; the old session stays. | Nothing immediate; the next tick tries again. |
| Another device started a Vault Key rotation | `PauseForRotation` sets `sync_paused`; no record is applied and every local commit fails with `app.sync.paused`. | A `Sync: Paused for rotation` event is emitted; commands fail with `Sync is paused.` |
| The rotation finishes | `ResumeAfterRotation` clears the flag and emits `Idle`. The request-password flag is ignored, and the stored key set is not refreshed, so only a later unlock can pick up a key this device does not hold. | A `Sync: Idle` event is emitted. A commit with a key the keyring does not hold fails with `app.sync.stale_key`. |
| A local commit loses the revision race and the rebase conflicts | The local object is deleted and the winner is applied; the local operations are not committed. | The command fails with `app.sync.rebase_conflict`: `Sync paused because of a conflict.` |
| A local commit finds a rotated key it does not hold before upload | The commit fails before any object is uploaded. | `app.sync.stale_key`: `The vault key changed. Unlock again, then retry.` |
| The upload succeeds but the fresh listing does not show the object (`sync.revision.missing`) | The commit fails and the object is not deleted; it may win later. | The command fails with the sync message, although the change may still appear after a later poll. |
| A late winner at or below a revision the applied log no longer names | Not detected. Names are dropped by compaction and by a launch restore. | Nothing; the device keeps the record it already applied. |

The window receives `Idle`, `PausedForRotation`, `Conflict` and `Offline`. `SyncState::Polling` and `Committing` exist in the protocol and have UI labels, but the core never emits them. A failed tick emits `Offline`; the next successful tick emits `Idle` again.

The connection-status line shows the latest global event through `global_event_summary`, for example `Sync: Conflict`, and the Operations page's Live activity keeps the recent events. There is no "Synced ... ago" indicator, and Settings does not show the last synced revision.

```mermaid
flowchart TD
    A["Poll or commit failure"] --> B{"Failure"}
    B -->|"provider list or download"| C["Tick fails; Offline; next tick repeats"]
    B -->|"key version or decode"| D["Same; progress blocked at that revision"]
    B -->|"thumbnail write"| E["Projection ahead of session; next apply fails db.rebuild.record_sequence"]
    B -->|"missing next revision, snapshot ahead"| F["Rebuild SnapshotAhead; Idle then Conflict"]
    B -->|"late duplicate winner"| G["Rebuild LateWinner; projection replaced"]
    B -->|"rebuild"| H["Rebind rolled back; old session stays"]
    B -->|"rotation open"| I["Paused for rotation; commits fail app.sync.paused"]
    B -->|"local commit loses race"| J["app.sync.rebase_conflict or app.sync.stale_key"]
```

## Links

Concepts: [Sync protocol](../concepts/sync-protocol.md), [Local projection](../concepts/local-projection.md), [Operation journals](../concepts/operation-journals.md), [Vault lifecycle](../concepts/vault-lifecycle.md), [Master Vault](../concepts/master-vault.md), [Unified virtual drive](../concepts/unified-drive.md), [Error model](../concepts/error-model.md), [UI and core message bus](../concepts/ui-bus.md).

Crates: [app](../crates/app.md), [sync](../crates/sync.md), [vault](../crates/vault.md), [db](../crates/db.md), [crypto](../crates/crypto.md), [provider-api](../crates/provider-api.md), [provider-gdrive](../crates/provider-gdrive.md), [protocol](../crates/protocol.md), [ui-nsh](../crates/ui-nsh.md).

Related flows: [Delete](delete.md) and [Upload](upload.md) both commit through the commit path in Steps.

Rustdoc: [`plan_poll`](../api/sync/polling/fn.plan_poll.html), [`PollAction`](../api/sync/polling/enum.PollAction.html), [`RebuildReason`](../api/sync/polling/enum.RebuildReason.html), [`AppliedLog`](../api/sync/polling/struct.AppliedLog.html), [`RevisionCandidate`](../api/sync/revision/struct.RevisionCandidate.html), [`select_revision_winner`](../api/sync/revision/fn.select_revision_winner.html), [`resolve_revision_race`](../api/sync/revision/fn.resolve_revision_race.html), [`RevisionResolution`](../api/sync/revision/enum.RevisionResolution.html), [`rebase`](../api/sync/rebase/fn.rebase.html), [`RebasePlan`](../api/sync/rebase/struct.RebasePlan.html), [`verify_commit`](../api/sync/envelope/fn.verify_commit.html), [`CommitVerification`](../api/sync/envelope/enum.CommitVerification.html), [`rotation_phase`](../api/sync/rotation/fn.rotation_phase.html), [`replay`](../api/vault/state/fn.replay.html), [`VaultState`](../api/vault/state/struct.VaultState.html), [`plan_compaction`](../api/vault/compaction/fn.plan_compaction.html), [`SyncStateChanged`](../api/protocol/struct.SyncStateChanged.html), [`SyncState`](../api/protocol/enum.SyncState.html), [`VaultRevision`](../api/types/struct.VaultRevision.html), [`ChangeRecordHeader`](../api/types/struct.ChangeRecordHeader.html), [`AppError`](../api/app/enum.AppError.html).

Tests: `crates/sync/tests/polling_apply.rs`, `polling_late_rebuild.rs` and `polling_rotation.rs` pin the action plans. `crates/sync/tests/winner_selection.rs`, `revision_resolution.rs` and `provider_local_integration.rs` pin winner ordering, including duplicate names with different creation times. `crates/sync/tests/rebase_conflicts.rs`, `rebase_merge.rs` and `rebase_branches.rs` cover the conflict reasons and the merge repairs. `crates/app/tests/commit_verification.rs` covers catching up over four revisions, re-encryption after a foreign rotation, stale-key refusal and the conflict event after a compaction gap.

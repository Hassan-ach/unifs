# Sync protocol

## What it is

Unifs writes vault metadata as separate provider objects: snapshots, change records and envelopes. The sync protocol is the rule set that orders those objects into vault revisions, chooses one winner for each revision, applies the contiguous prefix locally, and reconciles local work that was written from the same base as another device's work. Envelope races, compaction and Vault Key rotation use the same protocol.

```mermaid
flowchart LR
    OBJ["provider objects: envelopes, snapshots, change records"] --> LIST["listing"]
    LIST --> WIN["winner per revision"]
    WIN --> PREFIX["contiguous prefix"]
    PREFIX --> APPLY["apply to VaultState and projection"]
    APPLY --> REBASE["rebase local pending work"]
```

## Why the project uses it

The provider API offers listing, upload, download and delete. It offers no transaction across objects and no compare-and-swap. Two unlocked devices can both write revision 41 from base 40. The protocol derives one order and one winner from the provider listing alone, so every device converges without a server. The decisions are pure functions inside `sync`, so races are tested without a network.

```mermaid
sequenceDiagram
    participant A as device A
    participant P as provider listing
    participant B as device B
    A->>P: upload change-41-aaaa
    B->>P: upload change-41-bbbb
    P-->>A: both objects
    P-->>B: both objects
    Note over A,B: same listing, same ranking, same winner
```

## How it works in Unifs

### Vault objects and names

| Object | Name | Written by |
| --- | --- | --- |
| Envelope | `envelope-<20-digit envelope revision>` | Vault create, password change, recovery, Vault Key rotation |
| Snapshot | `snapshot-<20-digit vault revision>` | Vault create, Vault Key rotation, compaction |
| Change record | `change-<20-digit vault revision>-<8 lowercase hex>` | Every commit |
| Recovery copy | 32 lowercase hex characters (recovery location) | Vault create, recovery-key unlock, recovery-set replacement |

Every revision field is decimal, zero-padded to 20 digits. A change-record suffix is four random bytes. [`ChangeRecordName`](../api/vault/struct.ChangeRecordName.html) parses and formats the change-record name; the other names follow the same shape.

```mermaid
flowchart LR
    subgraph VAULT["Unifs/Vault"]
        E["envelope-00000000000000000001"]
        S["snapshot-00000000000000000040"]
        C["change-00000000000000000041-1a2b3c4d"]
    end
    subgraph RECOVERY["Unifs/Recovery"]
        R["32 hex lookup"]
    end
```

Listing filters by parsing. `VaultStore::change_records`, `envelopes` and `snapshots` skip every object whose name does not parse. One foreign or malformed object does not stop a poll.

A change-record header carries `vault_id`, `revision`, `base_revision`, `device_id`, `created_at` and `operations`. [`prepare_change_record`](../api/sync/fn.prepare_change_record.html) builds a record with `revision = state.revision() + 1` and `base_revision = state.revision()`. [`VaultState::apply_change_record`](../api/vault/struct.VaultState.html) rejects a different vault id, a revision that is not the next one, and a base that differs from the current revision.

### Poll loop

The background sync task waits `sync.poll_interval` between polls. It polls only while a session exists, meaning the vault is unlocked, and `sync_flow::prepare` skips the poll while a rebuild, rotation, Master move or migration is in progress. A poll locks `CoreState` briefly to take a snapshot, drops the lock for listing and downloads, and locks again to apply results, so provider latency does not block commands. A failed poll is logged with its error code, publishes `SyncState::Offline`, and is retried at the next interval.

One poll:

1. Loads the vault store for the Master account and lists the vault location in pages of 1000.
2. Parses change records and snapshots, and takes the newest snapshot revision.
3. Calls [`plan_poll`](../api/sync/fn.plan_poll.html) with the device's [`PollState`](../api/sync/struct.PollState.html) and [`PollInput`](../api/sync/struct.PollInput.html).
4. Translates each returned [`PollAction`](../api/sync/enum.PollAction.html) into `PollWork` while still unlocked (downloading and decoding records), then executes the work in order under the lock.

`plan_poll` turns the device state and the listed heads into an ordered action list.

```mermaid
flowchart TD
    A[poll starts] --> B{paused for rotation?}
    B -- yes --> C{rotation finished?}
    C -- yes --> D[ResumeAfterRotation]
    C -- no --> E[no action]
    B -- no --> F{rotation started by another device?}
    F -- yes --> G[PauseForRotation]
    F -- no --> H[group records and select one winner per revision]
```

The apply and rebuild decisions follow the winner selection.

```mermaid
flowchart TD
    H[group records and select one winner per revision] --> I{an applied revision has a different winner?}
    I -- yes --> J[Rebuild: LateWinner]
    I -- no --> K[apply winners from applied_through + 1 while contiguous]
    K --> L{any apply action?}
    L -- yes --> P[Apply actions]
    L -- no --> M{next revision missing and snapshot ahead?}
    M -- yes --> N[Rebuild: SnapshotAhead]
    M -- no --> O[no action]
```

| Action | Effect in `app` |
| --- | --- |
| `Apply { revision, name }` | Download and decrypt in the unlocked plan phase; then apply the record, update the projection, advance the applied log and publish `SyncState::Idle`. |
| `Rebuild { reason: LateWinner }` | Rebuild from the newest snapshot and the change records. No conflict event from the action itself. |
| `Rebuild { reason: SnapshotAhead }` | The same rebuild, then publish `SyncState::Conflict`. |
| `PauseForRotation` | Set `sync_paused`, publish `SyncState::PausedForRotation`. |
| `ResumeAfterRotation` | Clear `sync_paused`, publish `SyncState::Idle`. |

While paused, `plan_poll` returns no `Apply` actions. Remote changes wait until the other device finishes the rotation.

### Applying a change record

An `Apply` action downloads the object with a size cap of `vault.object_limit_bytes`, 268435456 bytes by default. It decodes the container header to read the key version, loads that Vault Key, and decodes the change record with a decode cap of `vault.decode_limit_bytes`, 134217728 bytes by default.

`app::commit::apply_record` performs these steps:

1. Returns early when the session revision is already at or above the record revision.
2. Applies the record to [`VaultState`](../api/vault/struct.VaultState.html), which checks the vault id, sequence and base.
3. Applies every operation to the SQLite projection in one transaction.
4. Writes returned thumbnails into the thumbnail cache.
5. Replaces the session state.

The caller then:

1. Records the revision and winner name in [`AppliedLog`](../api/sync/struct.AppliedLog.html).
2. Stores `remote_revision`, `last_poll` and `envelope_revision` in the projection's sync state.

Each operation uses a request id derived from `(revision, operation_index)`, so a record always produces the same journal rows.

```mermaid
flowchart TD
    A["Apply action"] --> B["download with the object limit"]
    B --> C["decode header: key version"]
    C --> D["load Vault Key"]
    D --> E["decode record with the decode limit"]
    E --> F["VaultState::apply_change_record"]
    F --> G["SQLite transaction: one request id per operation"]
    G --> H["write thumbnails"]
    H --> I["replace session state"]
    I --> J["AppliedLog record and sync state"]
```

### Rebuild

A rebuild loads the newest decodable snapshot by revision, applies every later change record whose winner is present and decodable, and reconstructs both `VaultState` and the SQLite projection. It stops at the first missing or undecodable record. A truncated rebuild still publishes the state it reached and emits `SyncState::Conflict`.

| Reason | Detected by | Meaning |
| --- | --- | --- |
| `LateWinner` | [`RebuildReason`](../api/sync/enum.RebuildReason.html) from `plan_poll` | An earlier-created object for an already applied revision appeared later. The applied projection used the wrong record for that revision. |
| `SnapshotAhead` | `plan_poll` | The next revision is missing and a snapshot exists above the applied revision. The snapshot can replace the missing records; compaction is the usual cause. |

Unlocking a vault also rebuilds: `vault_flow::unlock` discovers the envelope and runs the same snapshot-plus-records replay. A successful rebuild seeds the applied log with the winner names it replayed.

```mermaid
flowchart TD
    A["newest decodable snapshot"] --> B["replay change records from snapshot + 1"]
    B --> C{"winner missing, key missing or decode failed?"}
    C -- no --> D["VaultState and projection at the last revision"]
    C -- yes --> E["stop at the gap: truncated"]
    E --> F["publish the reached state with SyncState::Conflict"]
    D --> G["seed AppliedLog with the replayed winner names"]
```

### Commit

A local command does not wait for the poll; it commits its operations immediately through `commit_ops`, which uses the same revision rules and rebase.

```mermaid
flowchart TD
    A{sync paused?} -- yes --> B[app.sync.paused]
    A -- no --> D[apply contiguous winners, rebase pending operations]
    D --> E[prepare record at current revision + 1]
    E --> F[encode with current Vault Key and upload]
    F --> G{observed key version equals published?}
    G -- no --> H[delete upload, re-encode under the observed key, upload]
    H --> I[list records and resolve the revision race]
    G -- yes --> I
    I --> J{local record is the winner?}
    J -- yes --> R[return the revision]
    J -- no --> L[delete own record, apply the winner, rebase pending operations]
    L --> M{pending operations empty?}
    M -- yes --> R
    M -- no --> D
```

The catch-up step is a loop. A device that is four revisions behind applies them one by one and rebases its pending operations after each winner. The loop ends when the local record wins or when a rebase conflict stops it.

Commit outcomes:

| Outcome | Result |
| --- | --- |
| Local object is the winner | Apply the record locally and return its revision. |
| Local object loses | Delete the local object, apply the winner, rebase, and retry on the winner's base. |
| Rebase has any conflict | Fail with `app.sync.rebase_conflict`. The winner is already applied; the local operations are not committed. |
| Vault Key changed and is unavailable | Delete the upload and fail with `app.sync.stale_key`. |
| Sync is paused | Fail with `app.sync.paused`. |

Envelope publication during rotation or recovery uses a separate path. `VaultStore::publish_envelope` uploads, lists and selects; if its object is not selected it deletes the object and returns `app.envelope.conflict`.

### Concurrent revisions

[`select_revision_winner`](../api/sync/fn.select_revision_winner.html) filters candidates to one revision and takes the minimum by:

1. the provider object's `created_at`;
2. the four suffix bytes;
3. the provider object id.

All three values come from the listing. The same listing produces the same winner on every device, regardless of paging order. The header's `created_at` is not used for ranking.

```mermaid
flowchart TD
    C["candidates for revision N"] --> R1["min by provider created_at"]
    R1 --> R2["then four suffix bytes"]
    R2 --> R3["then provider object id"]
    R3 --> W["winner"]
    W --> LOCAL{"local object listed with the same name and id?"}
    LOCAL -- no --> M["sync.revision.missing"]
    LOCAL -- yes --> SAME{"is it the winner?"}
    SAME -- yes --> WON["RevisionResolution::Won"]
    SAME -- no --> LOST["Lost: winner, delete local id, retry revision + 1"]
```

[`resolve_revision_race`](../api/sync/fn.resolve_revision_race.html) is called after an upload with the local candidate and a fresh listing:

- If the local object is not in the listing with the same name and object id, it returns `sync.revision.missing` with kind `Integrity`.
- If the local object is the winner, it returns [`RevisionResolution::Won`](../api/sync/enum.RevisionResolution.html).
- Otherwise it returns `Lost` with the winning candidate, the local object id to delete, and `retry_revision = winner revision + 1`. A losing local record whose winner is at `u64::MAX` fails with `sync.revision.overflow`.

The losing device deletes its own object. It then downloads and applies the winner and rebases its pending operations onto the winner's state.

### Rebase

[`rebase`](../api/sync/fn.rebase.html) takes the local operations, the winning record and the state after that record. It first records every node, deleted node, account, configuration field and pending operation the winner touched. It then replays the local operations in order against a working tree.

Name collisions are repaired: a created or renamed node gets the first free `name (2).ext`, starting at suffix 2 and keeping the extension. A move whose target name is taken emits a `NodeUpdated` rename followed by the `NodeMoved`. The output can therefore be longer than the input.

Structural problems are not repaired. They become conflicts, and the plan is all-or-nothing: [`RebasePlan`](../api/sync/struct.RebasePlan.html) returns an empty operation list when any conflict exists. Each conflict carries the local `operation_index` and a [`RebaseConflictReason`](../api/sync/enum.RebaseConflictReason.html).

| Group | Reasons |
| --- | --- |
| Node and tree | `SameNode`, `NodeMissing`, `NodeExists`, `Root`, `MissingParent`, `ParentNotFolder`, `MoveIntoDeletedFolder`, `Cycle`, `FolderNotEmpty`, `NotAFile`, `NameTooLong` |
| Account, config and pending work | `SameAccount`, `AccountExists`, `AccountMissing`, `AccountInUse`, `ConfigField`, `PendingMissing`, `SamePending` |
| Rotation | `Rotation` |

`SameNode` is broad: any local operation on a node the winner touched conflicts, even when the two field patches would not overlap. Per-field merging exists only for `ConfigChanged`. A rotation marker in the local operation list always conflicts; a rotation marker in the winner is ignored.

```mermaid
flowchart LR
    L["local pending operations"] --> R["rebase"]
    W["winning record"] --> TOUCH["collect touched nodes, accounts, config fields and pending ops"]
    S["state after the winner"] --> TOUCH
    TOUCH --> REPLAY["replay local operations in order"]
    REPLAY --> NAME{"name collision?"}
    NAME -- yes --> FIX["first free name 2.ext, or rename then move"]
    NAME -- no --> KEEP["keep the operation"]
    FIX --> OUT["RebasePlan"]
    KEEP --> OUT
    OUT --> CONFLICT{"any conflict?"}
    CONFLICT -- yes --> EMPTY["empty operation list"]
    CONFLICT -- no --> OPS["merged operations"]
```

### Envelopes

[`select_envelope`](../api/sync/fn.select_envelope.html) takes the highest envelope revision, then the earliest `created_at`, then the smaller provider object id. A newer envelope revision always beats an older one, whatever the creation time.

[`resolve_envelope_race`](../api/sync/fn.resolve_envelope_race.html) applies the same listed-local rule as the revision race. A loser gets the winning envelope, its own object id to delete, and `retry_revision = winner revision + 1`. A missing local envelope is `sync.envelope.missing`; an overflow is `sync.envelope.overflow`.

The current publication path is `VaultStore::publish_envelope`: upload the envelope, list, select, and if the uploaded object is not selected, delete it and return `app.envelope.conflict`. The pure `resolve_envelope_race` function has tests but no caller in `app`.

[`verify_commit`](../api/sync/fn.verify_commit.html) compares two [`EnvelopeHead`](../api/sync/struct.EnvelopeHead.html) values: the head this device published and the head it observes. Only the key version decides the result. An envelope revision change alone returns `Current`. A key-version change returns `ReencryptAndReupload`, and the commit deletes the uploaded record and re-encodes it under the observed Vault Key.

```mermaid
flowchart TD
    E["envelope objects"] --> S["select_envelope: highest revision, then earliest created_at, then smaller object id"]
    S --> R{"uploaded object selected?"}
    R -- yes --> K["keep it"]
    R -- no --> D["delete the upload, app.envelope.conflict"]
    H["verify_commit: published vs observed EnvelopeHead"] --> KV{"key version equal?"}
    KV -- yes --> CUR["Current"]
    KV -- no --> RE["ReencryptAndReupload with the observed key version"]
```

### Rotation and compaction

[`rotation_phase`](../api/sync/fn.rotation_phase.html) reads the pending Vault Key rotation operation and the local device id:

| Phase | Condition | Poll behavior |
| --- | --- | --- |
| `Idle` | No open rotation | Normal poll. |
| `OpenBySelf` | The rotation was started by this device | Normal poll. |
| `OpenByOther` | The rotation was started by another device | `PauseForRotation`; no apply. |

```mermaid
flowchart LR
    P["pending rotation operation and local device id"] --> PH{"phase?"}
    PH -- "no open rotation" --> IDLE["Idle: normal poll"]
    PH -- "started by this device" --> SELF["OpenBySelf: normal poll"]
    PH -- "started by another device" --> OTHER["OpenByOther: PauseForRotation, no apply"]
```

[`rotation_guard`](../api/sync/fn.rotation_guard.html) refuses to start a rotation when the caller reports uncommitted local work (`sync.rotation.local_pending`) or when a pending operation belongs to another device (`sync.rotation.other_device_pending`). The app passes `false` for the uncommitted flag.

Compaction runs after a successful local commit, through `commit::after_commit`. It does not run after a poll. It is skipped when there is no session or when a rotation is open.

[`plan_compaction`](../api/vault/fn.plan_compaction.html) triggers when any of these is true:

| Trigger | Condition |
| --- | --- |
| Count | At least `compaction.max_records` change records sit above the latest snapshot. Default 100. |
| Age | The latest snapshot is at least `compaction.max_age` old and records exist above it. Default 604800000 ms (7 days). |
| Missing snapshot | No snapshot exists and the live revision is above 0. |
| Cleanup | A snapshot for the live revision exists and change records still exist. |

```mermaid
flowchart LR
    C["live revision and snapshot list"] --> PLAN["plan_compaction"]
    PLAN --> T{"count, age, missing snapshot or cleanup trigger?"}
    T -- no --> NONE["no plan"]
    T -- yes --> WRITE["write the snapshot if the live revision has none"]
    WRITE --> VERIFY["check size and MD5, download and decode"]
    VERIFY --> DELETE["delete records at or below the live revision, keep the newest keep_snapshots snapshots"]
```

When it writes a snapshot, the writer uploads `snapshot-<live revision>`, checks the stored size and the MD5 checksum when the provider returns one, downloads it and decodes it before deleting anything. In the cleanup path it downloads and decodes the existing live-revision snapshot before deleting. It then deletes change records at or below the live revision and keeps the newest `compaction.keep_snapshots` snapshots (default 3). `AppliedLog::prune_below` drops winner names at or below the live revision but keeps the applied-through revision.

### Applied log

[`AppliedLog`](../api/sync/struct.AppliedLog.html) holds a contiguous `applied_through` revision and the winner name for revisions still in the window. `record` accepts the next revision, or replaces the name for a revision at or below `applied_through` that already has a winner. It rejects a gap with `sync.poll.out_of_order`. `new` rejects a winner above `applied_through` with `sync.poll.inconsistent`.

The log is memory state. A rebuild seeds it from the snapshot and replayed records. A launch restore seeds it with the projection revision and an empty winner map.

```mermaid
flowchart LR
    A["applied_through = 40"] --> B["winners map for revisions still in the window"]
    C["record revision 41"] --> B
    C --> D["applied_through = 41"]
    E["record revision 41 again"] --> F["replace the winner name only"]
    G["record revision 43"] --> H["sync.poll.out_of_order"]
```

## Where it lives in the code

| Crate | Path | Role |
| --- | --- | --- |
| [`sync`](../crates/sync.md) | `crates/sync/src/polling.rs` | `PollState`, `PollInput`, `PollPlan`, [`plan_poll`](../api/sync/fn.plan_poll.html), `AppliedLog`. |
| `sync` | `crates/sync/src/revision.rs` | Candidate parsing, winner selection and the revision race. |
| `sync` | `crates/sync/src/rebase/` | `rebase`, conflict reasons, working tree. |
| `sync` | `crates/sync/src/envelope.rs` | Envelope selection, envelope race, commit verification. |
| `sync` | `crates/sync/src/commit.rs` | [`prepare_change_record`](../api/sync/fn.prepare_change_record.html). |
| `sync` | `crates/sync/src/rotation.rs` | Rotation phase and guard. |
| `sync` | `crates/sync/src/name.rs` | Suffix construction and first-free name search. |
| `sync` | `crates/sync/src/transfer.rs` | `upload_object` helper for a whole vault object. |
| `sync` | `crates/sync/src/orphan.rs` | [`plan_orphan_scan`](../api/sync/fn.plan_orphan_scan.html), a report only. |
| `sync` | `crates/sync/src/projection.rs` | `ProjectionPort`; no workspace implementation, and `app` does not call it. |
| `sync` | `crates/sync/src/error.rs` | Stable codes and kinds. |
| [`app`](../crates/app.md) | `crates/app/src/sync_task.rs` | Interval loop and shutdown. |
| `app` | `crates/app/src/sync_flow.rs` | Executes poll actions. |
| `app` | `crates/app/src/commit.rs` | Catch-up, upload, envelope verification, race resolution, rebase, projection apply. |
| `app` | `crates/app/src/vault_rebuild.rs` | Snapshot discovery and snapshot-plus-records rebuild. |
| `app` | `crates/app/src/compaction.rs` | Compaction writer and deletions. |
| `app` | `crates/app/src/objects.rs` | Listing filters, object download, envelope publication. |
| [`vault`](../crates/vault.md) | `crates/vault/src/state/` | `VaultState`, `apply_change_record`, `replay`. |
| `vault` | `crates/vault/src/compaction.rs` | [`CompactionPolicy`](../api/vault/struct.CompactionPolicy.html) and [`plan_compaction`](../api/vault/fn.plan_compaction.html). |
| `vault` | `crates/vault/src/names.rs` | Object-name grammar. |
| [`db`](../crates/db.md) | `crates/db/src/database/journal.rs` | Atomic projection apply for one change record. |
| `db` | `crates/db/src/rebuild.rs` | Snapshot-plus-records projection rebuild. |

The protocol is tested in `crates/sync/tests/` and `crates/app/tests/commit_verification.rs`. The tests cover winner ordering, late winners, snapshot-ahead rebuilds, rotation pauses, every rebase conflict, envelope races, catch-up over four revisions, re-encryption after a key change, stale-key refusal, and compaction gaps.

```mermaid
flowchart TB
    subgraph SYNC["sync: pure decisions"]
        POLL["polling.rs: plan_poll, AppliedLog"]
        REV["revision.rs: winner and race"]
        REB["rebase/: conflicts and names"]
        ENV["envelope.rs and rotation.rs"]
    end
    subgraph VAULT["vault"]
        STATE["state/: VaultState, apply, replay"]
        COMP["compaction.rs: plan_compaction"]
    end
    subgraph APP["app: orchestration"]
        TASK["sync_task.rs: interval loop"]
        COMMIT["commit.rs: catch-up, upload, race, rebase"]
        REBUILD["vault_rebuild.rs: snapshot plus records"]
        COMPACT["compaction.rs: writer and deletes"]
    end
    DB["db: projection apply and rebuild"]
    TASK --> POLL
    COMMIT --> REV
    COMMIT --> REB
    COMMIT --> ENV
    COMMIT --> STATE
    REBUILD --> STATE
    REBUILD --> DB
    COMPACT --> COMP
```

## Rules and invariants

- A change record applies only at `revision = current + 1` with `base_revision = current`. A gap is never skipped.
- Every device computes the same winner for the same listing. Ranking uses provider fields only: creation time, suffix, object id.
- A commit is final only when its record is the winner in a fresh listing. A loser deletes its object and rebases.
- Rebase is all-or-nothing. A plan with one conflict returns no operations.
- The highest envelope revision is current. The key version, not the envelope revision, decides whether an upload is still sealed correctly.
- While a rotation started by another device is observed, sync pauses: no change record is applied and no commit starts.
- Compaction never deletes a change record above the live revision. A device behind the snapshot rebuilds instead of applying a gap.
- Object names keep their fixed format. Listing skips names that do not parse.
- `AppliedLog` stays contiguous. It records a revision only at the next position, or replaces an existing winner.
- Errors keep a stable code and kind. A poll advances the applied revision only after each record's projection write succeeds.

```mermaid
flowchart TD
    GAP["record at N plus 2 while N plus 1 is missing"] --> STOP["not applied: a gap is never skipped"]
    STOP --> SNAP{"snapshot above the missing revision?"}
    SNAP -- yes --> REBUILD["rebuild from the snapshot instead"]
    SNAP -- no --> WAIT["wait for the missing record"]
    UPLOAD["commit uploaded"] --> FRESH["fresh listing"]
    FRESH --> WIN{"own record is the winner?"}
    WIN -- yes --> FINAL["commit is final"]
    WIN -- no --> LOSE["delete own object, apply the winner, rebase"]
    ROT["rotation started by another device"] --> PAUSE["sync pauses: no apply, no commit"]
```

## Limitations and trade-offs

- Sync is pull-only. A remote change becomes visible after the next poll, up to `sync.poll_interval` later (60 seconds by default).
- The app ignores `PollPlan::next_poll_at` and schedules the next poll from its own interval timer (`crates/app/src/sync_task.rs`). The field is produced and tested but unused.
- `ResumeAfterRotation` carries `request_password: true` from `plan_poll`, but `app` only clears the pause flag (`crates/app/src/sync_flow.rs`). A key that changed during the rotation is not fetched; the next commit either re-encrypts with a key already in the keyring or fails with `app.sync.stale_key`.
- If the provider listing does not yet show the object just uploaded, the commit fails with `sync.revision.missing` and does not delete that object. It can become visible and win later, while the user saw a failure.
- The applied log's winner names are memory state. After a launch restore the map is empty, and after compaction `prune_below` drops old names. A late earlier winner at or below those revisions is not detected.
- `SameNode` is coarse. Any local operation on a node touched by the winner conflicts, even when the patches are disjoint. Only `ConfigChanged` merges per field.
- A malformed or missing record at revision N blocks progress at N. It is bypassed only when a device that already applied revision N or later compacts a snapshot and removes the record, after which the blocked device rebuilds.
- Compaction has no cross-device lock. Two devices can compact at the same time; duplicate snapshot names and concurrent deletes are tolerated by name-based selection, but no lease prevents the overlap.
- Envelope rollback to an older genuine revision is not detected. Selection uses the highest revision that is listed.
- The orphan scan is a report with a safety window. Nothing deletes orphans automatically, and the scan is exposed as a manual app call.
- The app passes `local_uncommitted = false` to `rotation_guard`, so the guard's uncommitted-local branch is not exercised by the current rotation flow.
- An empty operation list is rejected by `app` with the code `sync.projection.apply`, not `sync.commit.empty`. `sync.commit.empty` is only reachable by calling `prepare_change_record` directly.
- Vault objects are downloaded whole. A poll does not stream or apply a partial record, and the object and decode limits bound the work per object.
- A rebase conflict fails the command after the winning record has already been applied. The user's operations are lost and must be repeated on the new state.

```mermaid
flowchart TD
    PROTO["the protocol guarantees"] --> G1["same winner from the same listing"]
    PROTO --> G2["contiguous apply with no skipped revision"]
    PROTO --> G3["all-or-nothing rebase"]
    PROTO -.->|"does not guarantee"| N1["prompt visibility: pull only, up to one poll interval"]
    PROTO -.-> N2["detecting a late winner below the applied window"]
    PROTO -.-> N3["automatic repair of a malformed record at N"]
    PROTO -.-> N4["cross-device locking for compaction"]
```

# sync

## Purpose

`sync` decides what a device should do with the vault objects it can see, and returns that decision as data. It compares vault revisions, picks winners among duplicate objects, parses change-record and envelope names, plans polls, detects conflicts and builds rebase plans, coordinates Vault Key rotation, plans orphan scans, picks free node names and uploads vault objects through a provider port.

It does not download, decrypt, encode, verify hashes, write the database or schedule itself. `app` performs those steps and passes the results back in.

```mermaid
flowchart LR
    IN["listed vault objects and local state"] --> SYNC["sync: decisions as data"]
    SYNC --> OUT1["winner and race resolutions"]
    SYNC --> OUT2["PollPlan: Apply, Rebuild, Pause, Resume"]
    SYNC --> OUT3["RebasePlan: operations or conflicts"]
    SYNC --> OUT4["RotationPhase and guard"]
    SYNC --> OUT5["orphan plan, free names, upload"]
    APP["app: performs downloads, writes, scheduling"] -.-> SYNC
```

## Position in the workspace

Dependencies (`crates/sync/Cargo.toml`):

- [`types`](types.md): `VaultRevision`, `EnvelopeRevision`, `ChangeRecordHeader`, `VaultOp`, `NodeId`, `AccountId`, `DeviceId`, `KeyVersion`, `Timestamp`, `ErrorKind`.
- [`support`](support.md): the `Clock` and `Rng` traits used by `prepare_change_record`, and `ErrorKindOf`.
- [`provider-api`](provider-api.md): `ObjectInfo`, `StorageProvider`, `ObjectName`, `MimeType`, `ProviderObjectId`, `CancelFlag`.
- [`vault`](vault.md): `ChangeRecordName`, `EnvelopeObjectName` and `VaultState` for name parsing and rebase input.
- `thiserror` for the error type.

`sync` does not depend on [`db`](db.md), [`app`](app.md), [`crypto`](crypto.md), [`storage`](storage.md) or the provider implementations. It sees providers only through the `provider-api` traits.

`app` is the only dependent. It calls the crate from `crates/app/src/sync_flow.rs` (poll planning), `crates/app/src/commit.rs` (change-record intent, race resolution, commit verification), `crates/app/src/vault_rotation/` (rotation guard and envelope selection), `crates/app/src/vault_recovery/` and `crates/app/src/vault_rebuild.rs` (envelope selection, applied log), `crates/app/src/builder/app.rs` (orphan scan), `crates/app/src/objects.rs` (object upload) and `crates/app/src/state/mod.rs` (holds `AppliedLog`). [`ui-nsh`](ui-nsh.md) and [`daemon`](daemon.md) never import it; they observe results through [`protocol`](protocol.md).

The crate exists so that the decisions above can be tested without a network, a database or a clock, while the effects stay in `app`. The protocol it implements is described in [sync protocol](../concepts/sync-protocol.md).

```mermaid
flowchart LR
    APP["app"] --> SF["sync_flow: poll planning"]
    APP --> CM["commit: intent, race, verification"]
    APP --> VR["vault_rotation: guard, envelope selection"]
    APP --> RC["vault_recovery / vault_rebuild"]
    APP --> OS["objects: upload, orphan scan"]
    APP --> ST["state: AppliedLog"]
    SF --> SYNC["sync"]
    CM --> SYNC
    VR --> SYNC
    RC --> SYNC
    OS --> SYNC
```

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    provider_api --> sync
    support --> sync
    types --> sync
    vault --> sync
    sync --> app
    app["app"]
    provider_api["provider-api"]
    support["support"]
    sync["sync"]
    types["types"]
    vault["vault"]
```

## Main types and traits

| Name | Rustdoc link | Role |
| --- | --- | --- |
| `RevisionCandidate` | [struct.RevisionCandidate.html](../api/sync/struct.RevisionCandidate.html) | A listed object whose name parsed as a change record. |
| `change_record_candidate` | [fn.change_record_candidate.html](../api/sync/fn.change_record_candidate.html) | Turns an `ObjectInfo` into a `RevisionCandidate` or `sync.name.change`. |
| `select_revision_winner` | [fn.select_revision_winner.html](../api/sync/fn.select_revision_winner.html) | Picks one candidate for a given vault revision. |
| `resolve_revision_race` | [fn.resolve_revision_race.html](../api/sync/fn.resolve_revision_race.html) | Decides whether the local record won or must be deleted and retried. |
| `RevisionResolution` | [enum.RevisionResolution.html](../api/sync/enum.RevisionResolution.html) | `Won { name }` or `Lost(LostRecord)`. |
| `LostRecord` | [struct.LostRecord.html](../api/sync/struct.LostRecord.html) | Winning candidate, the local object to delete, and the retry revision. |
| `CommitIntent` | [struct.CommitIntent.html](../api/sync/struct.CommitIntent.html) | Change-record name plus header, ready to encode and upload. |
| `prepare_change_record` | [fn.prepare_change_record.html](../api/sync/fn.prepare_change_record.html) | Builds a record one revision above the current state. |
| `EnvelopeCandidate` | [struct.EnvelopeCandidate.html](../api/sync/struct.EnvelopeCandidate.html) | A listed object whose name parsed as an envelope. |
| `envelope_candidate` | [fn.envelope_candidate.html](../api/sync/fn.envelope_candidate.html) | Turns an `ObjectInfo` into an `EnvelopeCandidate` or `sync.name.envelope`. |
| `select_envelope` | [fn.select_envelope.html](../api/sync/fn.select_envelope.html) | Picks the current envelope by highest revision. |
| `resolve_envelope_race` | [fn.resolve_envelope_race.html](../api/sync/fn.resolve_envelope_race.html) | Same decision as the revision race, for envelopes. |
| `EnvelopeResolution`, `EnvelopeLost` | [enum.EnvelopeResolution.html](../api/sync/enum.EnvelopeResolution.html), [struct.EnvelopeLost.html](../api/sync/struct.EnvelopeLost.html) | Envelope outcome and its delete-and-retry payload. |
| `EnvelopeHead` | [struct.EnvelopeHead.html](../api/sync/struct.EnvelopeHead.html) | Envelope revision plus key version, as published or observed. |
| `verify_commit` | [fn.verify_commit.html](../api/sync/fn.verify_commit.html) | Compares two heads and says whether the upload is still current. |
| `CommitVerification` | [enum.CommitVerification.html](../api/sync/enum.CommitVerification.html) | `Current` or `ReencryptAndReupload { key_version }`. |
| `AppliedLog` | [struct.AppliedLog.html](../api/sync/struct.AppliedLog.html) | Contiguous applied-through revision plus the winner name per revision. |
| `PollState`, `PollInput` | [struct.PollState.html](../api/sync/struct.PollState.html), [struct.PollInput.html](../api/sync/struct.PollInput.html) | What the device has applied, and what one poll observed. |
| `plan_poll` | [fn.plan_poll.html](../api/sync/fn.plan_poll.html) | Produces the ordered actions for one poll and the next poll time. |
| `PollPlan`, `PollAction` | [struct.PollPlan.html](../api/sync/struct.PollPlan.html), [enum.PollAction.html](../api/sync/enum.PollAction.html) | The plan and its actions: apply, rebuild, pause, resume. |
| `RebuildReason` | [enum.RebuildReason.html](../api/sync/enum.RebuildReason.html) | `LateWinner` or `SnapshotAhead`, with the revisions that explain it. |
| `RotationObservation` | [enum.RotationObservation.html](../api/sync/enum.RotationObservation.html) | What this poll saw about an open rotation. |
| `RotationPhase` | [enum.RotationPhase.html](../api/sync/enum.RotationPhase.html) | `Idle`, `OpenBySelf` or `OpenByOther`. |
| `rotation_phase`, `rotation_pause_required` | [fn.rotation_phase.html](../api/sync/fn.rotation_phase.html), [fn.rotation_pause_required.html](../api/sync/fn.rotation_pause_required.html) | Reads the rotation state of a vault state for one device. |
| `rotation_guard` | [fn.rotation_guard.html](../api/sync/fn.rotation_guard.html) | Refuses a rotation start when it would interleave with other work. |
| `RebasePlan` | [struct.RebasePlan.html](../api/sync/struct.RebasePlan.html) | Rebased operations plus conflicts; `is_mergeable()`. |
| `RebaseConflict`, `RebaseConflictReason` | [struct.RebaseConflict.html](../api/sync/struct.RebaseConflict.html), [enum.RebaseConflictReason.html](../api/sync/enum.RebaseConflictReason.html) | Which local operation failed and why. |
| `rebase` | [fn.rebase.html](../api/sync/fn.rebase.html) | Replays local operations on top of the winning record. |
| `suffixed_name`, `next_free_name` | [fn.suffixed_name.html](../api/sync/fn.suffixed_name.html), [fn.next_free_name.html](../api/sync/fn.next_free_name.html) | `name (2).ext` construction and first-free search. |
| `plan_orphan_scan` | [fn.plan_orphan_scan.html](../api/sync/fn.plan_orphan_scan.html) | Splits unreferenced objects into candidates and deferred ones. |
| `OrphanCandidate`, `OrphanPlan` | [struct.OrphanCandidate.html](../api/sync/struct.OrphanCandidate.html), [struct.OrphanPlan.html](../api/sync/struct.OrphanPlan.html) | Candidate with age, and the report of both lists. |
| `ProjectionPort` | [trait.ProjectionPort.html](../api/sync/trait.ProjectionPort.html) | Port with `apply_record` and `rebuild`. |
| `apply_winner`, `rebuild_projection` | [fn.apply_winner.html](../api/sync/fn.apply_winner.html), [fn.rebuild_projection.html](../api/sync/fn.rebuild_projection.html) | Hand a record or a rebuild request to the port. |
| `upload_object` | [fn.upload_object.html](../api/sync/fn.upload_object.html) | Single-piece upload of one vault object through a provider. |
| `Error` | [struct.Error.html](../api/sync/struct.Error.html) | Stable code plus `ErrorKind`. |

```mermaid
classDiagram
    class RevisionCandidate
    class RevisionResolution {
      Won
      Lost
    }
    class EnvelopeCandidate
    class EnvelopeResolution {
      Won
      Lost
    }
    class AppliedLog
    class PollState
    class PollInput
    class PollPlan {
      actions
      next_poll_at
    }
    class RebasePlan {
      operations
      conflicts
      is_mergeable()
    }
    class ProjectionPort {
      apply_record()
      rebuild()
    }
    RevisionCandidate --> RevisionResolution
    EnvelopeCandidate --> EnvelopeResolution
    AppliedLog --> PollState
    PollState --> PollPlan
    PollInput --> PollPlan
```

## How it works

### One poll

`plan_poll` is called with the device's `PollState` (applied log, paused flag) and a `PollInput` (listed change records, rotation observation, now, interval, newest snapshot revision). It checks, in this order:

```mermaid
flowchart TD
    A["PollState, PollInput"] --> B{"paused for rotation?"}
    B -->|yes| C{"observation Finished?"}
    C -->|yes| C1["ResumeAfterRotation request_password"]
    C -->|no| C2["no actions"]
    B -->|no| D{"StartedByOther?"}
    D -->|yes| D1["PauseForRotation"]
    D -->|no| E["group records by revision, select one winner"]
    E --> F{"recorded winner differs from the listed one?"}
    F -->|yes| F1["Rebuild LateWinner, nothing else"]
    F -->|no| G["walk applied_through + 1, emit Apply while contiguous"]
    G --> H{"no apply and next revision missing?"}
    H -->|yes, snapshot ahead| H1["Rebuild SnapshotAhead"]
    H -->|no| I["no actions"]
    B --> J["next_poll_at = now + poll_interval_ms, clamped"]
```

1. If the device is paused and the rotation observation is `Finished`, return one `ResumeAfterRotation { request_password: true }`. If it is paused and not finished, return no actions.
2. If the observation is `StartedByOther`, return `PauseForRotation` and nothing else.
3. Group the listed records by revision and select one winner per revision.
4. Scan the recorded revisions in ascending order. The first revision whose listed winner differs from the recorded name produces one `Rebuild { reason: LateWinner }`, and nothing else is returned.
5. Walk revisions upward from `applied_through + 1` and emit `Apply { revision, name }` while each next revision has a winner. Stop at the first gap.
6. If no apply action was produced and the next revision is missing, but a snapshot ahead of `applied_through` exists, return `Rebuild { reason: SnapshotAhead }`.

Every path also returns `next_poll_at = now + poll_interval_ms`, clamped on overflow.

### Winner selection

`select_revision_winner` filters candidates to the requested revision, then takes the minimum by: `created_at` ascending, then the four suffix bytes, then the provider object id. All three keys come from the listing, so the result does not depend on listing order.

`select_envelope` works in the other direction: it takes the highest envelope revision, then the same `created_at` and object-id tie-breaks. A newer envelope always beats an older one, whatever the creation time.

`resolve_revision_race` and `resolve_envelope_race` assume the local object is in the listing. If it is not, they fail with `sync.revision.missing` or `sync.envelope.missing`, because the provider listing is then inconsistent with what was uploaded. If the local object is the winner, the caller keeps it. Otherwise the result carries the winning candidate, the id of the local object to delete, and `retry_revision = winner revision + 1`.

### Commit

`prepare_change_record` returns a `CommitIntent` whose header has `revision = state.revision() + 1`, `base_revision = state.revision()` and `created_at` from the injected clock. The name is `ChangeRecordName::new(revision, rng)`, so the suffix is random. Empty operations are rejected with `sync.commit.empty`.

After the upload, `verify_commit` compares the envelope head the device published with the head it observes. If the key version differs, the caller deletes the uploaded object, re-encodes the record with the current Vault Key and uploads again.

### Rebase

`rebase(local_operations, winner, state_after_winner)` replays the local operations that were written against the previous revision onto the winner's result:

1. `collect_remote` scans the winner's operations and records every touched node, deleted node, touched account, changed config field and touched pending operation.
2. `Tree::from_state` copies parent, kind and name of every node into a working tree.
3. Each local operation is checked against that tree and the remote touch set. A conflict record is pushed and the operation is skipped; a clean operation is pushed to the output, possibly rewritten.
4. If any conflict exists, the plan returns an empty `operations` list and the conflicts. The plan is all-or-nothing.

Rewrites happen in three places: a create whose name is taken gets the next free suffixed name, a rename whose name is taken gets a suffixed name in the patch, and a move into a folder where the name is taken emits a `NodeUpdated` rename before the `NodeMoved`. Structural problems are not repaired: a create or move under a file, under a missing node, or under a node the winner deleted becomes a conflict.

The diagram traces one poll from the listed heads to a rebase: winner selection feeds `plan_poll`, which emits apply or rebuild, and `rebase` replays the pending local operations onto an applied winner, ending in operations or conflicts.

```mermaid
flowchart TD
    H["listed heads: RevisionCandidate"] --> P["plan_poll"]
    P -->|calls| W["select_revision_winner per revision"]
    P --> A["PollAction::Apply"]
    P --> B["PollAction::Rebuild"]
    A -->|winner| R["rebase(local_operations, winner, state_after_winner)"]
    R --> K["check each local VaultOp against RemoteTouch"]
    K --> O["RebasePlan.operations"]
    K --> C["RebasePlan.conflicts"]
```

### Rotation coordination

```mermaid
flowchart LR
    S["VaultState, device id"] --> P{"open rotation?"}
    P -->|no| I["RotationPhase::Idle"]
    P -->|yes| Q{"pending VaultKeyRotation started by this device?"}
    Q -->|yes| O1["OpenBySelf"]
    Q -->|no| O2["OpenByOther"]
    O2 --> R["rotation_pause_required = true"]
    G["rotation_guard"] --> L{"local uncommitted?"}
    L -->|yes| E1["sync.rotation.local_pending"]
    L -->|no| M{"pending op from another device?"}
    M -->|yes| E2["sync.rotation.other_device_pending"]
    M -->|no| OK["ok"]
```

`rotation_phase` reports `Idle` when the vault state has no open rotation, `OpenBySelf` when the pending rotation operation was started by this device, and `OpenByOther` otherwise. `rotation_pause_required` is true only for `OpenByOther`. `rotation_guard` refuses to start a rotation when the device has uncommitted local changes (`sync.rotation.local_pending`) or when any pending operation belongs to another device (`sync.rotation.other_device_pending`). `app` maps the phase to a `RotationObservation` for the next poll. The rotation flow itself is described in [Vault Key rotation](../concepts/vault-key-rotation.md).

### Orphan scan and names

`plan_orphan_scan` skips referenced objects, puts unreferenced objects older than `safety_window_ms` into `candidates`, and everything else into `deferred`. Objects with no parsed creation time or a future creation time are deferred. Both lists are sorted by `created_at`, name and provider object id. The function deletes nothing; it is a report.

`suffixed_name(name, ordinal)` inserts ` (ordinal)` before the last extension and rejects names longer than 255 Unicode scalars. `next_free_name(name, taken)` starts at ordinal 2 and returns the first candidate the predicate reports free.

### Upload

`upload_object` begins a provider upload session for the exact object length, sends the whole byte slice as piece 0 when it is non-empty, and finishes the session. It returns the provider's `ObjectInfo`.

### Projection

`ProjectionPort` is the only trait the crate defines. `apply_winner` forwards one winning change record to `apply_record`; `rebuild_projection` asks the port for a full rebuild. Both are thin wrappers so that the decision and the effect have one call site. No workspace crate implements the port yet; `crates/sync/tests/projection_port.rs` provides the only implementations. The target storage is described in [local projection](../concepts/local-projection.md).

## Key design decisions

- **Decisions are values, effects are ports.** Every function returns a plan, a resolution or an error. Downloads, deletes, uploads and projection writes happen outside the crate.
- **Duplicate change records are ranked by creation time, then suffix, then object id.** Every device computes the same winner from the same listing, and the ordering does not depend on the order the provider returned the objects in.
- **The highest envelope revision wins, even when it was created first.** The envelope's revision, not its creation time, decides which key material is current.
- **`rebase` is all-or-nothing.** A plan with any conflict returns no operations, so a caller never receives a partial record.
- **Conflicts are reported per local operation.** `RebaseConflict` carries `operation_index`, so the caller can name the operation the user wrote.
- **Polling never skips a revision.** `Apply` actions are emitted only for the next revision in order. A gap stops the walk and becomes a rebuild when a newer snapshot exists; without one the poll stays idle.
- **Name collisions are repaired; structural violations are conflicts.** A suffixed name is deterministic and safe to choose. A create under a missing parent, a cycle or an operation on the root has no safe repair.
- **`AppliedLog` prunes by revision.** `prune_below` keeps `applied_through` and drops only older winner names, so the sync position survives pruning.
- **`sync` reads rotation state but never writes it.** `rotation_phase` and `rotation_guard` work from a `VaultState` and the device id; `app` writes the pending operation.

```mermaid
flowchart LR
    D1["decisions are values, effects are ports"] --> P1["no I/O inside the crate"]
    D2["rank duplicates by created_at, suffix, object id"] --> P2["same winner on every device"]
    D3["highest envelope revision wins"] --> P3["revision, not creation time, decides"]
    D4["rebase all-or-nothing"] --> P4["never a partial record"]
    D5["polling never skips a revision"] --> P5["a gap stops apply"]
    D6["names repaired, structure conflicts"] --> P6["deterministic safe rewrites"]
```

## Errors

`sync::Error` holds a private `Cow<'static, str>` code and an `ErrorKind`. `code()` and `stable_kind()` are the accessors. `Error` implements `ErrorKindOf`, which lets a caller hand the kind to `support::retry_decision` without matching on the error type. Foreign errors keep their own code and kind through `From<vault::Error>`, `From<types::Error>` and `From<support::Error>`; they are not remapped to a `sync` code.

Only `Error::projection_apply()` and `Error::projection_rebuild()` are public; the other constructors are crate-private. A `ProjectionPort` implementation outside the crate returns these two codes.

The catalog is `Error::catalog()` and is pinned by `crates/sync/tests/fixtures/error_catalog.txt`. The handling model is described in [error model](../concepts/error-model.md).

| Code | Kind | Cause |
| --- | --- | --- |
| `sync.name.change` | `Integrity` | A listed object name is not a valid change-record name (prefix, digits, lowercase hex suffix, UTF-8). |
| `sync.name.envelope` | `Integrity` | The same, for envelope names. |
| `sync.revision.missing` | `Integrity` | The local change record is not in the provider listing. |
| `sync.revision.overflow` | `Integrity` | The retry revision or the next record revision would exceed `u64::MAX`. |
| `sync.envelope.missing` | `Integrity` | The local envelope is not in the provider listing. |
| `sync.envelope.overflow` | `Integrity` | An envelope retry revision would exceed `u64::MAX`. |
| `sync.commit.empty` | `Bug` | `prepare_change_record` was called with no operations; callers must not commit an empty record. |
| `sync.rebase.name_too_long` | `Integrity` | A suffixed name would exceed 255 scalars; surfaced as `RebaseConflictReason::NameTooLong`. |
| `sync.rebase.suffix_exhausted` | `Bug` | The ordinal passed to `suffixed_name` is below 2 or the `u32` counter overflowed. |
| `sync.poll.inconsistent` | `Integrity` | `AppliedLog::new` received a winner for a revision above `applied_through`. |
| `sync.poll.out_of_order` | `Conflict` | `AppliedLog::record` received a non-contiguous revision, or a revision below `applied_through` with no recorded winner. |
| `sync.rotation.local_pending` | `Conflict` | `rotation_guard` saw uncommitted local changes. |
| `sync.rotation.other_device_pending` | `Conflict` | `rotation_guard` saw a pending operation started by another device. |
| `sync.projection.apply` | `Transient` | A projection port returned this for a failed apply. |
| `sync.projection.rebuild` | `Transient` | A projection port returned this for a failed rebuild. |

```mermaid
flowchart TD
    E["sync::Error"] --> I["Integrity<br/>name.*, revision.missing, poll.inconsistent,<br/>rebase.name_too_long"]
    E --> C["Conflict<br/>poll.out_of_order, rotation.*"]
    E --> B["Bug<br/>commit.empty, rebase.suffix_exhausted"]
    E --> T["Transient<br/>projection.apply, projection.rebuild"]
    E --> F["foreign errors keep code and kind<br/>vault, types, support"]
```

Caller handling:

- `app` wraps the error in `AppError::Sync` and propagates it. `support::retry_decision` reads the same kind: `Transient` may be retried, while `Integrity`, `Conflict` and `Bug` map to `RetryAction::Fail`.
- Name errors mean the provider listing contains an object this build cannot interpret. `app` filters the listing with `if let Ok(candidate) = change_record_candidate(...)` (`crates/app/src/objects.rs`), so one unparsable object does not abort a poll. The error surfaces where a specific object must parse, such as the record this device just uploaded (`crates/app/src/commit.rs`).
- Projection errors are `Transient`, so a retry is meaningful by kind. No `app` code calls the port yet, so no retry is implemented today.

## Configuration and features

Cargo features: none. The crate has no `[features]` section. Dev-dependencies enable `support/test-util` and `testkit/test-util`; those features affect only tests.

`sync` reads no configuration itself. Two keys reach it as arguments:

| Key | Used by | Effect |
| --- | --- | --- |
| `sync.poll_interval` | `plan_poll` via `PollInput::poll_interval_ms` | Interval added to `now` to produce `next_poll_at`. Values above `i64::MAX` clamp the interval. |
| `orphan.safety_window` | `plan_orphan_scan` via `safety_window_ms` | Minimum object age before it may be reported as an orphan. |

Both are defined in `crates/support/src/config/fields.rs` with defaults `60_000` and `86_400_000` milliseconds. All keys are listed in [configuration](../concepts/configuration.md).

```mermaid
flowchart LR
    C1["sync.poll_interval<br/>default 60_000"] --> P["PollInput::poll_interval_ms"]
    P --> N["plan_poll: next_poll_at"]
    C2["orphan.safety_window<br/>default 86_400_000"] --> O["plan_orphan_scan"]
    O --> L["candidates vs deferred"]
```

Tunable constants:

- `NAME_MAX_SCALARS = 255` in `crates/sync/src/name.rs`. It is a protocol limit, not configuration.
- The ordinal counter starts at 2.

## Testing

Unit-level behavior lives in `crates/sync/tests/`, one file per concern:

| File | Covers |
| --- | --- |
| `winner_selection.rs` | Winner ordering, tie-breaks, foreign and non-UTF-8 names, `winner_order.txt` fixture. |
| `revision_resolution.rs` | Won/lost outcomes, delete target, retry revision, overflow, missing local record. |
| `envelope_race.rs` | Highest-revision envelope, tie-breaks, missing local envelope, overflow. |
| `commit_verification.rs` | Key-version comparison in both directions and the identical-head case. |
| `change_record_intent.rs` | Revision, base revision, clock and device fields; determinism per RNG seed; empty operations; clock and RNG failures. |
| `polling_apply.rs` | Contiguous apply, gaps, already-applied revisions, `AppliedLog` invariants, pruning, `u64::MAX`. |
| `polling_late_rebuild.rs` | Late-winner rebuild, first mismatched revision, suppression of apply actions. |
| `polling_rotation.rs` | Pause, resume, resume-once, self-started rotation, `next_poll_at` while paused. |
| `rebase_conflicts.rs`, `rebase_branches.rs`, `rebase_merge.rs` | Every `RebaseConflictReason`, name repair, move rewrite order, merges of disjoint work. |
| `numeric_suffix.rs` | Suffix format, extension rules, the 255-scalar bound, `suffixes.txt` fixture. |
| `orphan_scan.rs` | Referenced skip, age boundary, future and unparsed times, invalid ids, sort order. |
| `rotation_guard.rs` | Guard order, phases, pause requirement, mixed pending operations. |
| `projection_port.rs` | Both port methods and their stable error codes. |
| `error_catalog.rs` | Catalog content and order, uniqueness, `From` conversions, `Debug` output. |
| `provider_local_integration.rs` | `upload_object` against `provider-local`, zero-length upload, duplicate records with controlled creation times. |

Helpers:

- `crates/sync/tests/support/mod.rs` builds `ObjectInfo`, names, ids, `VaultState` (via `vault::VaultState::from_snapshot`), `VaultOp` values, pending operations and part records. Test files declare `mod support;`.
- `testkit` supplies `build_manual_clock`, `build_fixed_rng`, `build_failing_rng` and `poll_once` for driving provider futures.
- `provider-local` supplies a `MockFactory` whose `set_created_at` controls provider timestamps.

Fixtures: `tests/fixtures/error_catalog.txt`, `suffixes.txt`, `winner_order.txt`. They are read at runtime through `CARGO_MANIFEST_DIR`. `determinism_properties.rs` adds proptest properties: winner selection, orphan planning and disjoint rebase creates are independent of input order, and a free suffixed name is never taken and keeps its extension. The general test layers are described in [testing approach](../concepts/testing.md).

```mermaid
flowchart TD
    T["cargo nextest run -p sync"] --> W["winner and races<br/>winner_selection, revision_resolution, envelope_race"]
    T --> P["polling<br/>polling_apply, polling_late_rebuild, polling_rotation"]
    T --> R["rebase<br/>conflicts, branches, merge"]
    T --> H["helpers<br/>commit_verification, change_record_intent, rotation_guard"]
    T --> I["integration<br/>projection_port, provider_local_integration, error_catalog"]
    T --> G["full workspace gate<br/>fmt, clippy, nextest, deny, dependency rules"]
```

Run the crate tests with:

```sh
cargo nextest run -p sync
```

The full gate still has to pass before a work unit is presented: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo nextest run --workspace --all-targets`, `cargo deny check` and `bash scripts/check-dependency-rules.sh`.

## Gotchas

- `plan_poll` handles a paused device before anything else. While paused, listed records are ignored, but `next_poll_at` is still returned, so the caller keeps polling.
- `RotationObservation::Finished` produces no action when the device is not paused. A finished rotation is only meaningful as a resume signal.
- The `SnapshotAhead` check runs only when step 5 produced no apply action. A pending apply action always wins over a rebuild.
- `verify_commit` compares key versions only. A lower envelope revision with a newer Vault Key still triggers re-encryption.
- `resolve_revision_race` and `resolve_envelope_race` require the local object to appear in the listing with the same name and provider object id. Uploads that the provider has not yet made visible fail with an `Integrity` error rather than being retried silently.
- `AppliedLog::record` accepts a revision at or below `applied_through` only if that revision already has a winner, and replaces the name. This is how a late winner is recorded after a rebuild.
- `AppliedLog::prune_below` drops winner names at or below the revision but keeps `applied_through`. After pruning, `plan_poll` can no longer detect a late winner for a pruned revision, because it compares only names still in the log.
- Any node touched by the winning record conflicts with any local operation on that node, even when the two patches would not overlap (`RebaseConflictReason::SameNode`). Per-field merging exists only for `ConfigChanged`.
- A local move into a folder with a name collision produces two operations: the rename `NodeUpdated` first, then `NodeMoved`. The output length can exceed the input length.
- Rotation markers in the local operation list always conflict (`RebaseConflictReason::Rotation`), and markers in the winner are ignored. Local work can be rebased across another device's rotation start.
- `next_free_name` is called only when the desired name is taken. It still starts at ordinal 2, so callers that skip that check would rename a free file.
- `plan_orphan_scan` treats an unparsable provider object id as unreferenced. If the creation time is missing or in the future, the object is deferred instead.
- An unparsable change-record name never aborts a poll; `app` filters the listing before calling `plan_poll`. Only `change_record_candidate` on such an object returns `sync.name.change`.
- `upload_object` sends the whole slice as one piece regardless of size. It is used for vault objects, not for file parts.
- `plan_poll` returns `Result<PollPlan, Error>` but has no failing path today. Callers still use `?`, and the signature leaves the caller side unchanged if a check is added later.
- `Error::catalog()` order is asserted against the fixture. Adding or reordering a code requires updating `crates/sync/tests/fixtures/error_catalog.txt` in the same change.

```mermaid
flowchart LR
    A["paused device"] --> A1["records ignored, next_poll_at still set"]
    B["AppliedLog pruned"] --> B1["late winner no longer detectable"]
    C["any touched node"] --> C1["SameNode conflict, even for disjoint patches"]
    D["move with name collision"] --> D1["rename then move: output longer than input"]
    E["local rotation marker"] --> E1["always a Rotation conflict"]
    F["plan_poll returns Result"] --> F1["no failing path today"]
```

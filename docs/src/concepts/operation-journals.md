# Operation journals

## What it is

A journal is a durable state machine for one operation that touches both a provider and local state. Unifs keeps four storage journals — upload, download, delete and relocation — and a second family for key operations: password change, vault-key rotation, recovery-set replacement and Master move. Each journal records what was planned, how far the operation got, and the identifiers needed to finish or undo it after a restart.

## Why the project uses it

An upload, a delete or a migration spans three systems that cannot share a transaction: cloud objects, the vault change record and the SQLite projection. Between writing a part and committing the vault, the process can die. Without a journal the next start cannot tell whether an object is garbage, whether a vault commit landed, or whether a reservation is still real.

The journal makes that decidable. Steps are ordered so that every crash point has one answer: before the vault commit, undo the provider work; after it, finish the local projection; during it, look for the change record by name and decide. The same rows also prevent a retry from starting over and keep reservations honest.

## How it works in Unifs

### The four storage journals

| Journal | States | Crash decision |
| --- | --- | --- |
| [`UploadJournal`](../api/storage/struct.UploadJournal.html) | `Planned`, `Reserved`, `Uploading`, `PartsVerified`, `VaultCommitInFlight`, `VaultCommitted`, `Complete`, `RolledBack` | Roll back before the vault commit; resume the commit in flight; roll forward after it |
| [`DownloadJournal`](../api/storage/struct.DownloadJournal.html) | `Planned`, `PartsChecked`, `Streaming`, `Verified`, `Done`, `Flagged` | Resume while unfinished; nothing once done or flagged |
| [`DeleteJournal`](../api/storage/struct.DeleteJournal.html) | `Planned`, `MarkedDeleting`, `PartsDeleted`, `NodeRemoved`, `Done` | Nothing before marking; roll forward after it |
| [`RelocationJournal`](../api/storage/struct.RelocationJournal.html) | `Planned`, `Reserved`, `Copied`, `Verified`, `Committed`, `OldDeleted`, `Done`, `RolledBack` | Roll back before the commit; roll forward after it |

### The upload state machine

The upload journal advances from a planned part through piece upload to a completed vault commit.

```mermaid
stateDiagram-v2
    [*] --> Planned
    Planned --> Reserved: reserve
    Reserved --> Uploading: begin_part
    Uploading --> Uploading: piece_sent
    Uploading --> Uploading: begin_part / part_finished
    Uploading --> PartsVerified: parts_verified
    Reserved --> PartsVerified: parts_verified with no parts
    PartsVerified --> VaultCommitInFlight: vault_commit_started
    VaultCommitInFlight --> VaultCommitted: vault_committed
    VaultCommitted --> Complete: finish
    Planned --> RolledBack: rollback
    Reserved --> RolledBack: rollback
    Uploading --> RolledBack: rollback
    PartsVerified --> RolledBack: rollback
    VaultCommitInFlight --> RolledBack: rollback
```

`apply(event, now)` is a pure function from the current state and one event to a state change and an effect such as `Reserve`, `UploadPart { part_index }`, `VerifyParts`, `CommitVault`, `ResolveVaultCommit`, `DeleteParts` or `ReleaseReservations`. An event that does not belong to the state returns `storage.journal.invalid_transition` with both the state and the event token. The journal never performs I/O; the pipeline runs the effect and saves the journal.

Two details matter for recovery:

- `BeginPart` records the provider session token and the cloud object name. A part's token and `confirmed_offset` are therefore durable even though the pipeline does not currently resume them.
- `VaultCommitStarted { record }` records the change-record name before the vault record object is uploaded. That name is the only way to find out later whether the commit landed.

A part can only be begun if it is the next unfinished part (`next_unfinished`). This is what forces parts to run one at a time and in plan order.

### Persistence

Storage journals are stored in the SQLite `journal` table ([db](../crates/db.md)):

| Column | Content |
| --- | --- |
| `operation_id` | 16-byte [`OperationId`](../api/storage/struct.OperationId.html), primary key |
| `kind` | `upload`, `delete`, `migration` (plus non-storage kinds used by key operations) |
| `state` | `pending`, `applied` or `failed` |
| `payload` | CBOR-encoded [`JournalRecord`](../api/storage/enum.JournalRecord.html) |
| `created_at`, `updated_at` | Milliseconds; `updated_at` never moves backwards |

The payload codec is `app::journal_codec`: a CBOR enum variant name, then one struct per journal kind. States are encoded as small integers (for example upload `planned = 0`, `uploading = 2`, `vault_commit_in_flight = 7`), not as their names. Key journals use a different payload: a struct with a state string and two lists of lookup ids.

`DbStoragePorts` implements [`JournalStore`](../api/storage/trait.JournalStore.html) (`crates/app/src/storage_adapters/db_ports.rs`):

- An operation id and a request id are the same 16 bytes, mapped by `from_bytes` in both directions.
- Only upload, delete and migration journals are persisted. A download journal is silently dropped on save and never listed.
- A new operation appends a row in `pending`. An existing `pending` row is updated.
- A terminal state (`Complete` or `RolledBack` for upload, `Done` or `RolledBack` for relocation, `Done` for delete) marks the row `applied`, so a row is applied only when its work is finished or rolled back. An upload in `Complete` is deleted immediately after that; the other applied rows remain.
- `VaultCommitted` is not terminal. The row stays pending until `finish_upload` reaches `Complete` or the upload is rolled back, and recovery resumes and finalizes a row stranded there.
- A row that is not `pending` is never modified again. A late save returns `Ok` and changes nothing.
- Applied rows are pruned to the newest 1000; see [Retention](#retention).

```mermaid
flowchart TD
    SAVE["journal save"] --> KIND{"kind?"}
    KIND -- "upload, delete or migration" --> ROW["row: operation id, kind, state, payload"]
    KIND -- download --> DROP["dropped"]
    ROW --> PENDING["pending: append or update"]
    ROW --> TERM{"terminal state?"}
    TERM -- yes --> APPLIED["mark applied, a Complete upload deletes the row"]
    TERM -- no --> PENDING
```

The operation id is derived, not random, in `app`: the node id XOR the request id, with the first byte XORed by a tag (`1` upload, `2` download, `3` delete, `4` migration). Repeating the same command with the same request id therefore targets the same journal row.

### Retention

`Database::prune_journal` keeps only the newest `JOURNAL_RETAINED_ROWS` (1000) `applied` rows, ordered newest first by `created_at` then `operation_id` ([db](../crates/db.md)). `pending` and `failed` rows are never pruned: an unfinished operation and a recorded failure both stay recoverable. The prune runs after every command and again after startup recovery, so retention is a maintenance policy, not a hard cap - applied rows can exceed 1000 between two runs.

### The vault commit handshake

The upload pipeline stops at `PartsVerified`, and the journal is the handshake between `storage` and `app`:

1. `storage` reaches `PartsVerified` and calls the commit sink with `StorageChange::Upload`.
2. `app` builds the change record with the part list and the node patch, and calls `begin_vault_commit` with the record name. The journal moves to `VaultCommitInFlight`.
3. `app` uploads the change-record object and applies the record locally.
4. `app` calls `finish_upload`: `VaultCommitted`, release reservations, `Finish`, `Complete`. The row is deleted.

If step 3 or 4 fails, the journal names the record and stays in `VaultCommitInFlight` or `VaultCommitted`. Recovery can then ask whether that record is the winner at its revision.

```mermaid
sequenceDiagram
    participant S as storage
    participant A as app
    participant P as provider
    participant J as journal row
    S->>S: reach PartsVerified
    S->>A: CommitSink commit StorageChange::Upload
    A->>J: begin_vault_commit with the record name
    A->>P: upload the change-record object
    A->>A: apply the record locally
    A->>J: finish_upload: VaultCommitted, release, Finish, Complete
    J-->>A: row deleted
```

### Recovery

`UnifsApp::recover_interrupted` runs one pass ([app](../crates/app.md)):

1. Delete reservations whose journal row is missing or not pending.
2. Read all journal rows in `created_at` order.
3. For an upload row in `VaultCommitted` or `Complete`, applied or pending: roll forward - rebuild the part list from the journal, set the node to `Complete`, then run `finish_upload` to release reservations and close the row (a `Complete` upload row is deleted). An incomplete part list is an error.
4. For a pending `master_account_move` or `recovery_set_replacement`: release its reservations, mark it `failed`, and log a warning. The operation is abandoned, not completed: a Master move leaves the old account in place, and a recovery replacement keeps the previous copies.
5. For a pending entry that cannot be decoded: release its reservations and mark it `failed`.
6. For a pending upload in `VaultCommitInFlight`: look for the change record named in the journal. If it is the revision winner, apply it and finish the upload, finalizing the row. If it lost, delete that object and roll back. If it is absent, roll back.
7. For any other pending upload: roll back. Abort unfinished sessions and delete every journaled part object that the projection does not reference, with retries; only after cleanup succeeds release the reservations, mark the journal applied, and delete the node if it is still `Pending`. A cleanup failure leaves the row pending and is counted in `errors`.
8. For an applied upload row in `RolledBack`: sweep it. When it has no vault commit record, its leftover parts are cleaned up first; parts referenced by the projection are never deleted. A still-`Pending` node is then deleted.
9. For a pending delete: resume the delete from its saved state, then remove the node and finish.
10. For a pending migration: if any destination object name is already referenced by the projection, the commit landed, so release reservations and mark it applied. Otherwise delete the copied objects and release.

The sequence is idempotent: a second pass finds no pending work and returns zero counts. A `RecoveryReport` reports how many reservations, uploads, deletes and relocations were handled, and how many journal entries failed (`errors`). A failing entry is logged with its error code and does not stop the remaining entries.

```mermaid
flowchart TD
    A["pending upload"] --> B{"state?"}
    B -- VaultCommitInFlight --> C{"record winner?"}
    C -- yes --> D["apply and finish"]
    C -- lost --> E["delete the object, roll back"]
    C -- absent --> E
    B -- other --> F["roll back: delete unreferenced parts, release, mark applied"]
    G["pending delete"] --> H["resume from the saved state"]
    I["pending migration"] --> J{"destination name referenced?"}
    J -- yes --> K["release and mark applied"]
    J -- no --> L["delete the copies and release"]
    M["pending master move or recovery replacement"] --> N["release reservations, mark failed"]
```

### Key journals

Key operations use the same table and a different payload:

| Kind | States written by `app` |
| --- | --- |
| `password_change` | `started`, `new_envelope_uploaded`, `done` |
| `vault_key_rotation` | `started`, `dual_key_envelope_uploaded`, `new_snapshot_written`, `old_key_objects_removed`, `single_key_envelope_uploaded`, `rotation_finished`, `recovery_set_replaced`, `done` |
| `recovery_set_replacement` | `generated`, `new_copies_uploaded`, `user_confirmed`, `old_copies_deleted`, `done` |
| `master_account_move` | `started:<target account>`, `copied`, `roles_committed`, `done` |

The state machine itself lives in `crypto` as [`PasswordChangeJournal`](../api/crypto/struct.PasswordChangeJournal.html), [`RotationJournal`](../api/crypto/struct.RotationJournal.html) and [`RecoveryReplacementJournal`](../api/crypto/struct.RecoveryReplacementJournal.html): they validate transitions and return the next effect. `app` persists the state string and the recovery lookup ids, then calls `finish_key_journal` to write `done` and mark the row applied.

`recover_interrupted` handles key journals in two ways. A pending `master_account_move` or `recovery_set_replacement` is abandoned: its reservations are released, the row is marked failed, and a warning is logged. The other key journals are left alone and resumed by explicit `UnifsApp` methods (`resume_password_change`, `resume_rotation`, `rollback_recovery_replacement`) that look up the pending row and continue from its state. A Master move has no resume method: until a host runs the startup pass, a pending one blocks a new move with `app.operation.in_progress`. A pending recovery-set replacement blocks a new regeneration the same way.

```mermaid
flowchart LR
    PC["password_change"] --> PCS["started, new_envelope_uploaded, done"]
    ROT["vault_key_rotation"] --> ROTS["seven recorded steps to done"]
    RS["recovery_set_replacement"] --> RSS["generated, new_copies_uploaded, user_confirmed, old_copies_deleted, done"]
    MM["master_account_move"] --> MMS["started:target, copied, roles_committed, done"]
    PCS --> RESUME["explicit resume methods"]
    ROTS --> RESUME
    RSS --> ABANDON["startup pass abandons a pending one"]
    MMS --> ABANDON
```

### Daemon logs

The daemon also writes a structured log next to the database: `data_dir/logs/unifsd.jsonl` under the daemon data directory (`--data-dir` or `UNIFS_DATA_DIR`), one JSON object per line with `timestamp`, `level`, `target` and a `fields` object that holds `message` and the event fields. The `logs/` directory is created with mode 0700, and the plain text log still goes to stderr.

Writing never blocks the runtime. The tracing layer formats each event and hands the line to a bounded channel (4096 lines) drained by one writer thread; when the channel is full the line is dropped instead of waiting on disk. The file rotates by size: at 16 MiB the current `unifsd.jsonl` becomes `unifsd.1.jsonl`, older files shift up, and seven files are kept in total (`unifsd.jsonl` plus `unifsd.1.jsonl` to `unifsd.6.jsonl`).

The same files back the `logs` query and `unifs-cli logs` ([ui-cli](../crates/ui-cli.md)): the handler reads the newest files, caps the read at 4 MiB, skips partial or malformed lines, applies the minimum-level and substring filters and returns the newest lines first.

## Where it lives in the code

| Area | Path |
| --- | --- |
| Journal types, transitions, crash decisions | `crates/storage/src/journal/` ([storage](../crates/storage.md)) |
| Journal store port | `crates/storage/src/journal/mod.rs` |
| CBOR codec for storage and key journals | `crates/app/src/journal_codec/` ([app](../crates/app.md)) |
| SQLite implementation of both ports | `crates/app/src/storage_adapters/db_ports.rs` |
| Recovery pass | `crates/app/src/recovery/` |
| Vault commit handshake | `crates/app/src/commit.rs`, `crates/storage/src/upload/control.rs` |
| Journal table and queries | `crates/db/src/database/journal.rs`, `crates/db/src/schema.rs` ([db](../crates/db.md)) |
| Daemon log file, rotation and log query | `crates/daemon/src/logging.rs`, `crates/app/src/queries/logs.rs` ([daemon](../crates/daemon.md), [app](../crates/app.md)) |
| Reservation clean-up | `crates/db/src/control.rs`, `crates/app/src/state/startup.rs` |
| Key journal state machines | `crates/crypto/src/journal.rs` ([crypto](../crates/crypto.md)) |
| Key journal persistence | `crates/app/src/state/keys.rs` |
| Operation id derivation | `crates/app/src/ids.rs` |

```mermaid
flowchart TB
    subgraph STORAGE["storage"]
        JT["journal/: types, transitions, crash decisions"]
        JP["journal/mod.rs: JournalStore port"]
        HAND["upload/control.rs: vault commit handshake"]
    end
    subgraph APP["app"]
        CODEC["journal_codec/: CBOR"]
        PORTS["storage_adapters/db_ports.rs: SQLite ports"]
        REC["recovery/"]
        KEY["state/keys.rs: key journal persistence"]
    end
    subgraph OTHER["db and crypto"]
        DB["db: journal table"]
        CRYPTO["crypto: journal state machines"]
    end
    HAND --> JT
    JT --> JP
    JP --> PORTS
    PORTS --> DB
    CODEC --> PORTS
    CRYPTO --> KEY
    KEY --> PORTS
    REC --> PORTS
```

## Rules and invariants

- A journal changes state only through `apply`. Every illegal event is rejected, never ignored.
- The journal is saved after every state change and after every confirmed piece. A saved `confirmed_offset` is the last offset the provider accepted.
- A row that is `applied` or `failed` is immutable. Only `pending` rows are updated.
- A row is applied only when its work is finished or rolled back; a `VaultCommitted` upload is resumed and finalized by recovery, never abandoned in that state.
- The operation id is stable for one command, so a retry writes the same row instead of a second one.
- A reservation can only exist for a pending journal row, and is released before the operation reaches a terminal save.
- The vault commit record name is written before the record object is uploaded.
- The journal row is the source of truth over the projection. Recovery trusts the journal to decide whether provider objects are garbage.
- Recovery is idempotent and never deletes an object that the projection references.
- Key journals end with `done` and an applied row; their `lookup_ids` survive so a pending replacement can be rolled back.

```mermaid
flowchart TD
    A["journal row"] --> B["state changes only through apply"]
    B --> C["saved after every state change and confirmed piece"]
    C --> D{"row state?"}
    D -- pending --> E["may be updated"]
    D -- "applied or failed" --> F["immutable"]
    E --> G["reservation exists only while pending"]
    G --> H["released before the terminal save"]
    I["same request id"] --> J["same operation id and row"]
    K["recovery"] --> L["trusts the journal over the projection"]
    L --> M["idempotent, never deletes a referenced object"]
```

## Limitations and trade-offs

- **Recovery at startup is host-driven.** `recover_interrupted` is a public method on `UnifsApp` (`crates/app/src/builder/app.rs:30`); the daemon runs it at startup, while `ui-nsh` does not. After a crash the pending rows and orphan objects stay until a host runs the pass. Reservations are the exception: `CoreState::new` releases orphaned ones at startup.
- **Downloads are not durable.** A download journal drives the in-memory state machine but is dropped by the store, so an interrupted download is retried from the beginning by the next command.
- **Interrupted uploads are rolled back, not resumed.** The token and confirmed offset are persisted and `resume_part` exists, but recovery deletes the partial objects and the caller re-uploads the file. No production path calls `resume_part` or `remaining_upload_parts`. A `VaultCommitted` upload is the exception: recovery finishes it from the journal parts.
- **Rollback cleanup is retried, and a failure stays recoverable.** The storage rollback aborts unfinished sessions and deletes journaled parts with retries, treating not-found as success, and only then releases reservations and saves `RolledBack`. If deleting a part still fails, the error is logged and the journal stays before `RolledBack`, so the next recovery tries again; a `RolledBack` journal therefore proves that the recorded part objects were deleted, while an unfinished upload session may still expire at the provider.
- **The migration journal is written in bursts.** Copies are made first; `Reserved`, `Copied` and `Verified` are applied and saved together afterwards. A crash during copying is handled by probing destination object names, not by the journal state.
- **`after_crash` and `resume` are unused by the app.** Every journal exposes them and tests pin them, but recovery matches the concrete states itself.
- **A journal row is rewritten per piece.** Piece-level durability costs one SQLite update per confirmed piece, which is a lot of writes for a large file.
- **Applied rows wait for the next prune.** Retention deletes applied rows only when a command or startup recovery runs, so a daemon that stays idle between commands keeps them.
- **Key journals wait for the user.** The startup pass abandons an interrupted Master move or recovery-set replacement but never resumes a rotation or password change; those need the matching resume method and the password.

```mermaid
flowchart LR
    subgraph WEAK["durability gaps"]
        W1["download journal is dropped"]
        W2["rollback cleanup failure stays recoverable"]
        W3["migration journal written in bursts"]
    end
    subgraph UNUSED["present but unused"]
        U1["after_crash and resume"]
        U2["resume_part and remaining parts"]
    end
    subgraph COST["costs"]
        C1["one SQLite update per piece"]
        C2["applied rows wait for the next prune"]
        C3["key journals wait for the user"]
    end
    subgraph HOST["host-driven"]
        H1["recover_interrupted runs at startup"]
    end
    WEAK --> CONSEQ["cleanup failure stays recoverable; interrupted work restarts"]
    UNUSED --> CONSEQ
    COST --> CONSEQ
    HOST --> CONSEQ
```

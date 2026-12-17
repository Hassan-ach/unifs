# db

## Purpose

`db` owns the SQLite database behind the [local projection](../concepts/local-projection.md). It creates and migrates the schema, applies `VaultOp`s to the projection, keeps journal rows for interrupted operations, tracks reservations and sync state, searches node names, and rebuilds the projection from a snapshot plus change records.

It is not the source of truth and does not read vault objects. It never decrypts, never contacts a provider and never writes thumbnail files; it returns thumbnail bytes and a reference for the caller to store. It also holds no clock: every timestamp is passed in.

Two flavors share one API: a cloud database (`Database::open`, `Database::open_in_memory`) and a local database (`Database::open_local`, `Database::open_in_memory_local`).

```mermaid
flowchart LR
    V["validated snapshot and change records<br/>from app"] --> DB["db projection"]
    T["caller-supplied timestamps"] --> DB
    DB --> Q["queryable state<br/>nodes, accounts, parts, pending ops"]
    DB --> TH["ThumbnailAsset<br/>caller persists"]
    DB --> J["journal rows<br/>recovery"]
```

## Position in the workspace

- Depends on [`types`](types.md) for identifiers, records, `VaultOp`, revisions and `ErrorKind`, and on [`support`](support.md) for the `ErrorKindOf` trait. External dependencies: `rusqlite` (bundled SQLite), `rusqlite_migration`, `serde`, `ciborium`, `thiserror`. `proptest` is a dev-dependency only.
- [`app`](app.md) is the only crate that depends on it. `app` opens the database in `crates/app/src/builder/mod.rs::open_database`, applies change records in `crates/app/src/commit.rs::apply_record`, and adapts it to the storage ports in `crates/app/src/storage_adapters/db_ports.rs`.
- [`vault`](vault.md), [`sync`](sync.md) and [`storage`](storage.md) do not depend on `db`. The projection is fed from `vault` and `sync` output by `app`, not by those crates.
- `scripts/check-dependency-rules.sh` lists `db` in `ENGINE`: it must not depend on [`provider-gdrive`](provider-gdrive.md) or [`provider-local`](provider-local.md).
- It exists so that the expensive-to-recompute vault state has one durable, queryable copy with schema enforced by SQLite.

```mermaid
flowchart LR
    APP["app"] --> O["open_database<br/>builder/mod.rs"]
    APP --> A["apply_record<br/>commit.rs"]
    APP --> P["db_ports<br/>storage adapters"]
    O --> DB["Database"]
    A --> DB
    P --> DB
    DB --> Q["projection queries<br/>search, stats, reservations"]
```

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    support --> db
    types --> db
    db --> app
    app["app"]
    db["db"]
    support["support"]
    types["types"]
```

## Main types and traits

| Name | Rustdoc link | Role |
| --- | --- | --- |
| `Database` | [`Database`](../api/db/struct.Database.html) | Handle over one `rusqlite::Connection`; every read, write and migration goes through it. |
| `Projection` | [`Projection`](../api/db/struct.Projection.html) | Full snapshot of the projected state: vault id, local revision, config, pending ops, accounts, nodes, parts. |
| `NodeRow` | [`NodeRow`](../api/db/struct.NodeRow.html) | A `NodeRecord` plus its `thumb_ref`; the stored record has no inline thumbnail bytes. |
| `ApplyOutcome` | [`ApplyOutcome`](../api/db/struct.ApplyOutcome.html) | Result of applying one op: an optional `ThumbnailAsset` the caller must persist. |
| `RebuildOutcome` | [`RebuildOutcome`](../api/db/struct.RebuildOutcome.html) | Result of a rebuild: local revision, number of replayed change records, thumbnails to persist. |
| `ThumbnailAsset` | [`ThumbnailAsset`](../api/db/struct.ThumbnailAsset.html) | Thumbnail bytes with the `thumbs/<node_id>.thumb` reference to write them under. |
| `SearchHit` | [`SearchHit`](../api/db/struct.SearchHit.html) | Node id and name returned by `search`. |
| `Reservation` | [`Reservation`](../api/db/struct.Reservation.html) | Bytes reserved for one account by one transaction. |
| `SyncState` | [`SyncState`](../api/db/struct.SyncState.html) | Last known remote revision, last poll time and envelope revision. |
| `JournalEntry` | [`JournalEntry`](../api/db/struct.JournalEntry.html) | One journal row: operation id, kind, state, opaque payload, timestamps. |
| `JournalKind` | [`JournalKind`](../api/db/enum.JournalKind.html) | The nine operation kinds recorded in the journal. |
| `JournalState` | [`JournalState`](../api/db/enum.JournalState.html) | `Pending`, `Applied` or `Failed`. |
| `RotationMarker` | [`RotationMarker`](../api/db/struct.RotationMarker.html) | The single open key-rotation marker: scope, device, start time. |
| `Error` | [`Error`](../api/db/struct.Error.html) | Stable code, `ErrorKind` and `ErrorDetail`; `Display` prints the code. |
| `ErrorDetail` | [`ErrorDetail`](../api/db/enum.ErrorDetail.html) | Machine-readable sub-reason, used mainly by tests. |

```mermaid
classDiagram
    class Database {
      +open() open_local()
      +apply() commit_op()
      +rebuild()
      +search()
    }
    class Projection {
      vault id, local revision, config
      accounts, nodes, parts
    }
    class NodeRow {
      NodeRecord plus thumb_ref
    }
    class ApplyOutcome {
      optional ThumbnailAsset
    }
    class RebuildOutcome {
      revision, record count, thumbnails
    }
    class JournalEntry {
      operation id, kind, state
    }
    class RotationMarker
    class SyncState
    class Error {
      code, ErrorKind, ErrorDetail
    }
    Database --> Projection : returns
    Database --> ApplyOutcome
    Database --> RebuildOutcome
    Database --> JournalEntry
    Database --> RotationMarker
    Database --> SyncState
    Database --> Error
    ApplyOutcome --> ThumbnailAsset
    RebuildOutcome --> ThumbnailAsset
```

## How it works

### Opening and schema

```mermaid
flowchart TD
    A["open / open_local"] --> B["foreign_keys = 1, journal_mode = WAL"]
    B --> C{"flavor"}
    C -->|cloud| D["rusqlite_migration applies SCHEMA_V1, SCHEMA_V2, SCHEMA_V3"]
    D --> E{"user_version is 3"}
    E -->|no| X["db.schema.unsupported"]
    E -->|yes| F{"meta.schema_version"}
    F -->|digit string up to 3| G["ok, mirror updated to 3"]
    F -->|local-2 label or above 3| X
    C -->|local| H{"user_version"}
    H -->|0| I["run local_schema.sql in one transaction, set 3, write local-2"]
    H -->|up to 3| J["additive recovery_ack, keep or set 3"]
    H -->|above 3| X
    I --> K{"meta.schema_version is local-2"}
    J --> K
    K -->|yes| G2["ok"]
    K -->|no| X
```

1. `open` and `open_local` open the file; the `_in_memory` variants use `:memory:`.
2. Both configure the connection: `PRAGMA foreign_keys = 1` and `journal_mode = WAL`.
3. Cloud flavor: `rusqlite_migration` applies `SCHEMA_V1`, `SCHEMA_V2` (`command_results`) and `SCHEMA_V3` (`recovery_ack`) in order, then `user_version` must equal `SCHEMA_VERSION` (3).
4. Local flavor: when `user_version` is 0, `local_schema.sql` is executed in one transaction and `user_version` is set to 3. An existing local database gets an additive `CREATE TABLE IF NOT EXISTS recovery_ack`.
5. The `meta` row `schema_version` must then be consistent. Cloud stores the digit string; local stores the label `local-2`. A digit string above 3, a foreign label or a cross-flavor open returns `db.schema.unsupported`.

### Applying one vault op

`VaultOp`s come from `types`. There are two phases:

```mermaid
sequenceDiagram
    participant Caller
    participant Database
    participant Journal
    participant Projection
    Caller->>Database: append_vault_op(operation_id, revision, op, at)
    Database->>Journal: insert pending row, payload = CBOR of JournaledOp
    Caller->>Database: apply(revision, op, operation_id, at)
    Database->>Journal: read row, require vault_apply, pending, revision match
    Database->>Projection: apply_projection
    Projection->>Projection: thumbnail bound, validate shape, revision not below local
    Projection->>Projection: apply variant, raise local revision
    Database->>Journal: mark applied
```

1. `append_vault_op(operation_id, revision, op, at)` validates the thumbnail size and inserts a `pending` journal row of kind `vault_apply`. The payload is CBOR of `JournaledOp { revision, op }`. A duplicate operation id returns `db.journal.entry_exists`.
2. `apply(revision, op, operation_id, at)` requires that row: it must exist, be kind `vault_apply`, be `pending`, and its journaled revision must equal `revision`. The op is then applied to the projection and the row becomes `applied`, both in one transaction.

`commit_op` performs both phases in a single transaction, so a failed op leaves neither a journal row nor a projection change.

`apply_projection` (`crates/db/src/apply/mod.rs`) runs for every variant:

1. Validate the thumbnail size against `THUMBNAIL_MAX_BYTES`.
2. Call `VaultOp::validate_shape`.
3. Reject a revision below `local_revision` with `db.journal.revision_regression`.
4. Apply the variant. Node and part rules live in `crates/db/src/apply/nodes.rs` and `crates/db/src/apply/parts.rs`.
5. If the revision is above `local_revision`, store it.

Several ops may share one revision; the local revision only moves forward.

Variants cover accounts, nodes (`NodeCreated`, `NodeUpdated`, `NodeMoved`, `NodeDeleted`), parts, thumbnails, storage config, pending-op summaries and rotation markers. Tree rules: a root must be a folder and unique; every parent must be a folder; the root itself cannot be moved or deleted; a move may not make a node a descendant of itself. Content rules: parts must be contiguous and reference existing accounts; an account cannot be removed while parts use it; the vault format version cannot decrease. At most one rotation marker is open at a time.

### Applying a change record

`apply_change_record(record, operation_ids, at)` is the batch entry point used by `app` after `vault::apply_change_record` has accepted the record:

1. `record.validate_shape()` must pass.
2. `record.vault_id` must match the stored vault id.
3. `record.revision` must be exactly `local_revision + 1` and `record.base_revision` must equal `local_revision`.
4. `operation_ids` must have one id per operation.
5. In one transaction, each op gets its guarded journal row and is applied. Any error rolls back the whole batch.

### Rebuild

`rebuild` (or `rebuild_with_sync_state`) reconstructs the projection from `SnapshotPayload` plus contiguous `ChangeRecordHeader`s:

1. Validate the snapshot, the device id (a stored different device returns `db.meta.device_mismatch`) and the records (same vault, revisions contiguous from the snapshot revision).
2. Read the reservations, then clear `reservations`, `sync_state`, the journal rows of kind `vault_apply` and `rebuild`, `nodes`, `accounts` and the projection keys in `meta`.
3. Write device id, vault id, storage config, pending ops, a rotation marker when a pending op is `VaultKeyRotation`, and the snapshot revision.
4. Insert accounts, restore reservations for accounts that still exist, insert nodes breadth-first from the root, then insert parts grouped by file.
5. Insert an `applied` journal row of kind `rebuild`, then replay each record's ops through `apply_projection`, inserting one applied `vault_apply` row per op. Journal ids are deterministic: revision and operation index packed into a `RequestId` with `0xD8` in the top byte.
6. Return `RebuildOutcome` with the final revision, the record count and the thumbnails that survived later clears.

Everything runs in one transaction, so a failed rebuild leaves the previous projection intact.

The diagram shows how a change record reaches the projection and how rebuild reuses the same apply step.

```mermaid
flowchart TD
    A["ChangeRecordHeader<br/>decoded by vault"] --> B["Database::apply_change_record"]
    B --> C{"revision gate<br/>rev = local_revision + 1<br/>base_revision = local_revision<br/>else db.rebuild.record_sequence"}
    C -->|pass| D["journal row<br/>kind vault_apply, state pending<br/>payload = CBOR JournaledOp"]
    D --> E["codec::decode JournaledOp"]
    E --> F["apply_projection<br/>apply VaultOp"]
    F --> G["meta.local_revision"]
    G --> H["journal row<br/>state applied; commit"]
    J["SnapshotPayload +<br/>ChangeRecordHeader[]"] --> K["Database::rebuild"]
    K --> L["clear tables, insert snapshot rows,<br/>insert applied journal rows"]
    L -->|replay each record| F
```

### Search

```mermaid
flowchart LR
    Q["query text"] --> T["runs of alphanumeric characters"]
    T --> E["prefix terms, all required"]
    E --> F["node_names MATCH"]
    F --> J["join nodes on lower hex node id"]
    J --> O["order by bm25 then node id"]
    O --> L["limit"]
```

`search(query, limit)` tokenizes the query into runs of alphanumeric characters and builds an FTS5 expression of prefix terms, all required. It queries the `node_names` FTS5 table (`unicode61` tokenizer), joins back to `nodes` on `lower(hex(node_id))`, orders by `bm25(node_names)` then node id, and caps with `limit`. An empty query or `limit == 0` returns an empty list without running a query.

`node_names` is maintained by triggers on `nodes`, so insert, rename and delete keep the index in step.

### Reservations, sync state and command completion

- `reserve(transaction_id, account_id, bytes)` requires a `pending` journal row with the same id and an existing account, then upserts `(transaction_id, account_id)`. The value is absolute, not additive; `reserved_bytes` sums per account.
- `release_reservation` removes one pair; `release_transaction` removes every pair for a transaction; `release_orphaned_reservations` deletes rows whose transaction has no `pending` journal row. `app` sweeps orphans during startup in `crates/app/src/state/startup.rs`.
- `sync_state` and `set_sync_state` map the three keys `remote_revision`, `last_poll`, `envelope_revision` to and from `SyncState`. A missing key reads as `None`.
- `record_command_completion` inserts into `command_results`; `command_completed` checks it. `app` uses this to reject a repeated mutation command after a restart.

### Vault metadata

`initialize_vault` writes vault id, device id, revision 0, storage config and an empty pending list, and refuses a second initialization or a different device. `initialize_vault_with_snapshot` does the same and then calls the rebuild path inside the same transaction, so a new vault is projected from its snapshot atomically.

`bootstrap_vault_id` is a separate meta key used while accounts are connected before a vault exists. `insert_bootstrap_account` stores the id and the account together; `delete_bootstrap_account` clears the id when the last account is removed.

`recovery_lookups` is a comma-joined text list in `meta`. `recovery_acknowledged` reads the per-vault row of `recovery_ack`: a missing row means "not acknowledged".

## Key design decisions

- **The projection is a cache, not the source of truth.** `db` trusts the caller to pass ops derived from a validated snapshot or change record, and enforces only structural invariants. It never reads a vault object to confirm an op.
- **Journal first, then apply.** A vault op is written as a `pending` journal row before it changes the projection. A crash between the two leaves a row that names the exact revision and op, so recovery can tell what was in flight. `commit_op` keeps the two steps in one transaction when the caller does not need the two-phase form.
- **One revision can cover several ops.** `apply_projection` accepts a revision equal to the local revision and only rejects a lower one. A change record with several operations writes one revision once.
- **Thumbnails live outside SQLite.** Only `thumb_ref` is stored. `apply` and `rebuild` return `ThumbnailAsset` values, and `app` writes them under the cache directory. The database therefore stays small and never performs file I/O.
- **SQL constraints mirror Rust invariants.** Single-Master triggers, parent-must-be-a-folder triggers, `parts` must reference a file, one root folder, allowed enum text, length and range checks. A violation surfaces as `db.projection.constraint` instead of corrupting the projection.
- **Two flavors, one API.** The local database differs only in its `accounts.provider` check (`local` instead of `gdrive`) and in having `command_results` and `recovery_ack` from its first version. The `local-2` meta label makes a cloud file unusable as a local database and vice versa.
- **Rebuild is deterministic.** Replayed journal ids are derived from revision and index, so rebuilding the same snapshot and records twice produces the same rows, and the property test can compare a live database with a rebuilt one.
- **Opaque journal payloads except for `vault_apply`.** `append_journal` stores caller bytes for upload, delete, migration and key-operation kinds. Only `vault_apply` has a payload shape `db` itself encodes and decodes. The kinds and their owners are described in [operation journals](../concepts/operation-journals.md).
- **Stable codes plus a semantic kind.** Every failure has a `db.*` code, an `ErrorKind` for retry decisions and an `ErrorDetail` for tests. Any SQLite failure that is not a constraint violation collapses to `db.storage.failed`.

```mermaid
flowchart LR
    D1["projection is a cache"] --> P1["db never reads a vault object"]
    D2["journal first, then apply"] --> P2["a crash leaves a named in-flight row"]
    D3["one revision, several ops"] --> P3["equal revision accepted, lower rejected"]
    D4["thumbnails outside SQLite"] --> P4["no file I/O in the database"]
    D5["SQL constraints mirror Rust invariants"] --> P5["db.projection.constraint, no corruption"]
    D6["opaque journal payloads"] --> P6["only vault_apply is encoded by db"]
```

## Errors

There is one error type, `Error`, with `code()`, `kind()` and `detail()`. `Display` prints only the code. Constructors are crate-private. The handling rules shared with the other crates are in [error model](../concepts/error-model.md).

| Code family | Causes | Kind |
| --- | --- | --- |
| `db.open.failed` | The SQLite file cannot be opened. | `Transient` |
| `db.storage.failed` | Any other SQLite failure. | `Transient` |
| `db.schema.unsupported` | `user_version` or the `schema_version` label is ahead of this build, foreign or from the other flavor. | `Integrity` |
| `db.schema.migration` | `rusqlite_migration` reports an invalid or unrecognized user version. | `Bug` |
| `db.meta.uninitialized` | `ConfigChanged` on a database with no storage config. | `Integrity` |
| `db.meta.already_initialized` | `initialize_vault*` on a database that already has a vault id. | `Conflict` |
| `db.meta.device_mismatch` | Initialization or rebuild with a device id different from the stored one. | `Conflict` |
| `db.meta.invalid_value` | A meta value or wire enum does not parse. | `Integrity` |
| `db.serialization.encode` / `db.serialization.decode` | CBOR encoding fails / stored bytes do not decode. | `Bug` / `Integrity` |
| `db.journal.entry_missing`, `.entry_exists`, `.entry_not_pending`, `.kind_mismatch`, `.payload_mismatch`, `.revision_regression` | The two-phase journal contract is violated. | `Integrity` or `Conflict` |
| `db.projection.invalid_op`, `.invalid_node`, `.account_missing`, `.node_missing`, `.parent_missing`, `.parent_not_folder`, `.root_not_folder`, `.root_delete`, `.root_move`, `.cycle`, `.not_a_file`, `.parts_shape`, `.config_unsupported` | An op contradicts the projected tree or config. | `Integrity` |
| `db.projection.account_exists`, `.account_in_use`, `.node_exists`, `.root_exists`, `.master_exists`, `.rotation_open`, `.rotation_missing` | An op conflicts with existing state. | `Conflict` |
| `db.projection.constraint`, `.value_range` | A SQLite constraint fired / a byte count or row count does not fit the integer conversion used for storage or output. | `Integrity` |
| `db.rebuild.record_sequence`, `db.rebuild.snapshot_invalid` | Snapshot malformed, records from another vault or with a revision gap. | `Integrity` |
| `db.thumbnail.too_large` | Inline thumbnail above `THUMBNAIL_MAX_BYTES`. | `Integrity` |

```mermaid
flowchart TD
    E["db::Error"] --> T["Transient<br/>db.open.failed, db.storage.failed"]
    E --> I["Integrity<br/>schema, meta, journal, projection, rebuild"]
    E --> C["Conflict<br/>already_initialized, device_mismatch,<br/>account_exists, rotation_open"]
    E --> B["Bug<br/>serialization.encode, schema.migration"]
```

Callers handle errors by `kind`, not by text. `app` wraps the error as `AppError::Database` in `crates/app/src/error.rs`; its recovery-status query returns `false` when no vault is loaded and otherwise propagates the error; operation registration turns a repeated mutation into `app.operation.finished`; the command path maps a poisoned database lock to `app.database.unavailable`. `support`'s retry policy sees `kind` through `ErrorKindOf`, so `Integrity` failures are not retried. The desktop client has no per-code text for `db.*`; it shows the kind hint plus the code. `app.database.unavailable` has an exact sentence.

`From<rusqlite::Error>` is the only conversion. A `ConstraintViolation` maps to `db.projection.constraint`; every other variant maps to `db.storage.failed`, so the original SQLite message is not preserved.

## Configuration and features

The crate has no Cargo features, no environment variables and no config keys. Everything is fixed by the code or supplied by the caller.

Fixed constants:

| Constant | Value | Meaning |
| --- | --- | --- |
| `SCHEMA_VERSION` | `3` | Cloud schema version, mirrored in `user_version` and `meta.schema_version`. |
| `LOCAL_SCHEMA_LABEL` | `"local-2"` | Flavor label for local databases; not a numeric version. |
| `THUMBNAIL_MAX_BYTES` | `8192` | Imported from `types`; the inline thumbnail cap checked before any write. |

`meta` keys: `schema_version`, `vault_id`, `bootstrap_vault_id`, `device_id`, `local_revision`, `storage_config`, `pending_ops`, `rotation`, `recovery_lookups`. `sync_state` keys: `remote_revision`, `last_poll`, `envelope_revision`.

Other fixed values: thumbnail reference format `thumbs/{node_id}.thumb`; rebuild request id layout `0xD8` in the top byte, revision in bits 32–95, operation index in the low 32 bits; FTS5 tokenizer `unicode61`; `PRAGMA foreign_keys = 1`; `journal_mode = WAL`.

Values that look tunable but are contracts, not settings: the schema SQL, the wire text of the enum columns and the journal kind strings. Changing any of them is a migration, not a configuration change.

```mermaid
flowchart LR
    subgraph FIXED["fixed constants"]
        SV["SCHEMA_VERSION = 3"]
        LL["LOCAL_SCHEMA_LABEL = local-2"]
        TB["THUMBNAIL_MAX_BYTES = 8192"]
    end
    subgraph META["meta keys"]
        M["vault_id, device_id,<br/>local_revision, storage_config"]
    end
    subgraph SYNC["sync_state keys"]
        S["remote_revision, last_poll,<br/>envelope_revision"]
    end
    SV --> DB["Database"]
    LL --> DB
    TB --> DB
    M --> DB
    S --> DB
```

## Testing

- Unit tests in `crates/db/src/unit_tests.rs` cover schema objects against `tests/fixtures/schema_objects.txt`, the version mirror, foreign keys, idempotent opens, rejection of future versions and cross-flavor opens, bootstrap metadata, the local account/provider check, and a version 1 database migrating to 3 with its data.
- Integration tests in `crates/db/tests/` are split by area: `micro_apply.rs`, `micro_content.rs`, `micro_control.rs`, `micro_lifecycle.rs`, `micro_rebuild.rs`, `micro_search.rs`.
- `tests/fixtures/mod.rs` provides typed builders (`account_record`, `folder_node`, `file_node`, `part_record`, `snapshot_payload`, `change_record`), fixed timestamps `T0`–`T2`, and identifier helpers. `search_queries.txt` pins query-to-name results; `schema_objects.txt` pins the schema surface.
- `tests/property_replay.rs` uses `proptest` (64 cases) to apply random op sequences live and through a rebuild, then asserts the two projections, revisions and repeated rebuild outcomes are equal.
- Unit tests reach the connection through `Database::connection()`, defined only under `cfg(test)` in `crates/db/src/database/reservations/test_support.rs`. File-backed tests use a per-process temporary path and remove the database plus `-wal` and `-shm` files.

```mermaid
flowchart TD
    T["cargo nextest run -p db"] --> U["unit_tests.rs<br/>schema objects, version mirror, opens"]
    T --> M["integration tests in crates/db/tests"]
    M --> A["micro_apply, micro_content, micro_control"]
    M --> B["micro_lifecycle, micro_rebuild, micro_search"]
    M --> P["property_replay: proptest 64 cases<br/>live vs rebuild"]
    U --> FX["fixtures: schema_objects.txt,<br/>search_queries.txt, typed builders"]
    M --> FX
```

```sh
cargo nextest run -p db
```

## Gotchas

- `apply` checks the journaled revision but applies the `op` argument; the journaled op bytes are not compared with it. Callers must pass the same op they journaled.
- A journaled `vault_apply` payload is CBOR of `JournaledOp`; `append_journal` accepts any bytes. Only `append_vault_op` produces an entry that `apply` can use.
- Revisions may be equal, never lower. Two ops at revision 5 both succeed; an op at revision 4 after 5 returns `db.journal.revision_regression`.
- `NodeDeleted` for a missing node returns `Ok` and still marks the journal applied. Deletes are idempotent at this layer.
- Deleting a folder relies on `ON DELETE CASCADE` for child nodes and parts; the crate does not walk the tree itself.
- A root node is created only as a folder with no parent, and only once. Moving or deleting the root returns `db.projection.root_move` or `db.projection.root_delete`.
- `NodeUpdated` with `inline_thumbnail: Some(None)` clears `thumb_ref`. Thumbnail bytes are not stored in SQLite, so a cleared reference leaves any cache file for the caller to handle.
- An account cannot be removed while parts reference it; the check returns `db.projection.account_in_use` before the foreign key would fire.
- `parts` must be contiguous from index 0 and offset 0, and their total must equal `stored_size_bytes` when that field is set. Replacing parts deletes the old list first, inside the same transaction.
- `PartsSet` with an empty list is accepted while a file is still incomplete.
- `rebuild` deletes every `vault_apply` and `rebuild` journal row but keeps upload, delete, migration, password-change, rotation, recovery-set and Master move rows. Reservations for accounts absent from the snapshot are dropped.
- Rebuild sets the device id when none is stored; a later rebuild with another device fails. An in-memory database therefore accepts any first device.
- `initialize_vault_with_snapshot` expects an empty vault and calls the rebuild path inside its transaction. It must not be used to refresh an existing vault.
- The local meta label is `local-2`, while `schema_version()` reports `3` for both flavors. Do not treat the label as a version number.
- An existing local database only gains `recovery_ack`; `command_results` is part of the initial local schema, not an upgrade step.
- `search` treats non-alphanumeric characters as separators, so `report OR notes` becomes three required terms and matches only a name that contains all three. Only prefix matching and implicit AND are available.
- Search results are ordered by FTS5 `bm25`, then node id, so two names with equal score come back in id order.
- Nodes read back from the database always have `inline_thumbnail: None`. The bytes are not stored; use `thumb_ref` and the assets returned by `apply` or `rebuild`.
- `Database` is `Clone` and guards its one connection with an internal `Mutex`; `app` additionally holds it in `Arc<Mutex<Database>>` to serialize multi-step work.
- `Error` keeps the stable code and kind but discards the underlying SQLite error. Log the code and the operation, not an expected SQLite message.

```mermaid
flowchart LR
    A["apply uses the op argument"] --> A1["journaled bytes are not compared"]
    B["revisions may be equal"] --> B1["only a lower revision is rejected"]
    C["NodeDeleted on a missing node"] --> C1["Ok, journal still applied"]
    D["folder delete relies on CASCADE"] --> D1["db does not walk the tree"]
    E["Database is Clone with an internal Mutex"] --> E1["app wraps it in Arc Mutex<br/>for multi-step work"]
```

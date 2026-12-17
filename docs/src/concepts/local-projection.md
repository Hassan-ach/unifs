# Local projection

## What it is

The local projection is the SQLite database that each device keeps beside the vault. It holds a readable copy of vault metadata: accounts, nodes, file parts, storage configuration and pending operations. It also holds device-local state: operation journals, byte reservations, sync position, a name search index and the recovery acknowledgement. The projection is a cache of the vault, not the source of truth.

```mermaid
flowchart LR
    V["vault: snapshot and change records"] --> P["SQLite projection"]
    P --> M["vault metadata: accounts, nodes, parts, storage config, pending ops"]
    P --> D["device-local: journals, reservations, sync position, FTS, recovery ack"]
```

## Why the project uses it

Vault metadata lives in encrypted objects on a provider. Providers cannot list folders, search names or answer "which account holds part 3 of this file". Downloading and decrypting the whole vault for every list, search or download would be slow and would expose key material to every read path.

```mermaid
flowchart LR
    CLOUD["encrypted vault objects"] --> SLOW["download and replay for every read"]
    SLOW --> BAD["slow UI, keys in every read path"]
    LOCAL["SQLite projection"] --> FAST["fast list, search and part lookup"]
    LOCAL --> CRASH["durable journal before cloud I/O"]
```

SQLite gives the UI fast reads, gives file operations part locations, and gives crash recovery a durable journal before cloud I/O. The same schema enforces structural rules cheaply: one root folder, one Master account, folder parents and contiguous file parts.

## How it works in Unifs

### Database file and flavors

`db::Database` opens one SQLite file with foreign keys enabled and WAL journaling. The schema version is 3. The cloud flavor is created by `Database::open` and stores `gdrive` in `accounts.provider`. The local-provider flavor is created by `Database::open_local` and stores `local`. Both flavors share the same tables and constraints.

The local flavor writes the label `local-2` into `meta.schema_version`; `schema_version()` still reports 3. The cloud flavor migrates through schema versions 1 to 3 with `rusqlite_migration`. Opening a cloud database with the local opener, or the reverse, fails with `db.schema.unsupported`. The database path comes from `UnifsAppBuilder`; `None` selects an in-memory database.

```mermaid
flowchart TD
    OPEN["Database::open"] --> CLOUD["cloud flavor: provider gdrive, schema 1 to 3"]
    OPENL["Database::open_local"] --> LOCAL["local flavor: provider local, label local-2"]
    CLOUD --> MIX{"opened with the other opener?"}
    LOCAL --> MIX
    MIX -- yes --> ERR["db.schema.unsupported"]
    MIX -- no --> OK["same tables, schema_version 3"]
```

### Tables

| Table | Contents | Main constraints |
| --- | --- | --- |
| `meta` | Key/value metadata as text or CBOR blobs. | Primary key on `key`. |
| `accounts` | Connected storage accounts. | One master per database (triggers); provider must match the flavor; role and status are checked. |
| `nodes` | Folders and files. | One root per kind; the root must be a folder; parent must be a folder (triggers); name is 1 to 255 characters; file rows need a MIME type, folder rows must not have one. |
| `parts` | Provider objects that make up each file. | Primary key `(file_id, part_index)`; account reference is `ON DELETE RESTRICT`; `cloud_object_name` is exactly 32 characters. |
| `journal` | Operation journal and its payload. | `kind` and `state` are checked; state is `pending`, `applied` or `failed`. |
| `reservations` | Bytes reserved for an in-flight transaction. | Primary key `(transaction_id, account_id)`; account reference cascades. |
| `sync_state` | `remote_revision`, `last_poll`, `envelope_revision` as text values. | Primary key on `key`. |
| `command_results` | Completed request ids. | Primary key on `request_id`. |
| `node_names` | Full-text index of node names. | FTS5 with `unicode61`; kept current by triggers on `nodes`. |
| `recovery_ack` | Whether the user acknowledged the recovery set. | One row per vault. |

`meta` holds the database identity and projection position:

| Key | Value |
| --- | --- |
| `schema_version` | `3` for the cloud flavor, `local-2` for the local flavor. |
| `vault_id` | Vault id, as text. |
| `bootstrap_vault_id` | Vault id used by accounts connected before a vault exists. |
| `device_id` | This device's id. |
| `local_revision` | The highest vault revision applied to the projection. |
| `storage_config` | CBOR-encoded `StorageConfig`. |
| `pending_ops` | CBOR-encoded list of pending vault operations. |
| `rotation` | CBOR-encoded rotation marker, or absent. |
| `recovery_lookups` | Recovery copy lookup ids known to this device. |

The projection stores metadata and provider object locations, never file bytes. A part row holds the account id, provider object id, cloud object name, byte range, hashes and status.

```mermaid
flowchart TB
    subgraph VAULT_META["vault metadata"]
        A[accounts]
        N[nodes]
        PT[parts]
        SC["storage_config, pending_ops and rotation in meta"]
    end
    subgraph DEVICE["device-local"]
        J[journal]
        RS[reservations]
        SS[sync_state]
        CR[command_results]
        RA[recovery_ack]
    end
    N --> FTS[node_names]
```

### Applying a change record

`app::commit::apply_record` is the only live writer for vault records:

1. If the session revision is at or above the record revision, it returns without writing.
2. It applies the record to `VaultState`, which validates the vault id, the next revision and the base revision.
3. It derives one request id per operation from `(revision, operation_index)`.
4. It calls [`Database::apply_change_record`](../api/db/struct.Database.html), which writes every operation in one transaction.
5. It writes returned thumbnail bytes into the cache directory.
6. It swaps the session state.

`apply_change_record` checks `record.vault_id`, requires `record.revision = local_revision + 1` and `record.base_revision = local_revision`, and requires one operation id per operation. For each operation it inserts a `vault_apply` journal row, applies the operation, and marks the journal row applied, all inside the same transaction. The local revision advances with each operation but commits only with the transaction. A failure rolls back both the projection and the journal rows.

```mermaid
sequenceDiagram
    participant C as app::commit::apply_record
    participant V as VaultState
    participant D as Database
    C->>V: apply_change_record
    V-->>C: next state
    C->>C: request id per operation from revision and index
    C->>D: apply_change_record in one transaction
    D-->>C: outcomes and thumbnails
    C->>C: write thumbnails, replace session state
```

The per-operation writer lives in `crates/db/src/apply/`. It enforces tree and account rules that the SQL schema cannot express: parent kind, cycles on move, root protection, folder deletion with children, contiguous part indices and offsets, part ownership, and thumbnail size.

### Rebuilding

The rebuild routine (`db::rebuild::rebuild_in`) replaces the whole projection from a snapshot and a contiguous record list. It returns a [`RebuildOutcome`](../api/db/struct.RebuildOutcome.html) and runs in one transaction:

1. Validates the snapshot and the record sequence. Every record must be the next revision and use the snapshot's vault id.
2. Rejects a different `device_id` with `db.meta.device_mismatch`.
3. Saves existing reservations, then deletes reservations, sync state, `vault_apply` and `rebuild` journals, nodes, accounts and projection metadata (vault id, local revision, storage config, pending operations and rotation marker).
4. Writes device id, vault id, storage config, pending operations and the rotation marker, and sets the local revision to the snapshot revision.
5. Inserts accounts, then restores reservations for accounts that still exist.
6. Inserts nodes breadth-first from the root, children sorted by node id, then parts grouped by file and sorted by part index.
7. Writes one applied `rebuild` journal row and, for each replayed operation, a deterministic `vault_apply` row and its projection write.
8. Returns the final revision, the number of replayed records and the thumbnail payloads.

A failed rebuild leaves the previous projection intact; tests compare the full projection before and after each failure. Journals of other kinds (`upload`, `delete`, `migration`, `password_change`, `vault_key_rotation`, `recovery_set_replacement`, `master_account_move`) and `command_results` survive a rebuild. Sync state is cleared and written back only when the caller supplies it.

Rebuild is used on unlock, on a `LateWinner` or `SnapshotAhead` poll action, and when a vault is created with its first snapshot. The `app` rebuild always starts from the newest decodable snapshot and stops at the first missing or undecodable record.

The diagram shows the two write paths into the projection: a rebuild from a snapshot plus change records, and a live change record, with the tables each path writes and where the journal and marker rows sit.

```mermaid
flowchart TD
    S[snapshot] --> R[rebuild transaction]
    C[change records] --> R
    R --> A[accounts]
    R --> N[nodes]
    R --> P[parts]
    R --> M[meta: local_revision, rotation, pending_ops]
    R --> J[journal]
    N --> F[node_names]
    L[live change record] --> A
    L --> N
    L --> P
    L --> M
    L --> J
```

### Reading

Queries and file operations read the projection:

| Request | Reads |
| --- | --- |
| `ListFolder` | `children_of`, ordered by name then node id. |
| `GetFile` | `node` plus `parts`, for the part count. |
| `Search` | The FTS index, then `node` for each hit. |
| `ListAccounts` | `accounts`. |
| `GetStorageStats` | `accounts` plus `reservations`. |
| `GetSettings` | `storage_config`. |
| `GetRecoveryStatus` | Recovery count from the session and `recovery_ack`. |
| `GetThumbnail` | `nodes.thumb_ref`, then the thumbnail file in the cache. |

`ListFolder`, `GetFile`, `Search` and `GetThumbnail` hide nodes whose status is `pending` or `deleting`. A hidden node is not listed, opened or returned by search, but its row and parts remain until the delete completes.

```mermaid
flowchart LR
    Q["Query or file mutation"] --> P["projection"]
    P --> L["ListFolder: children_of"]
    P --> G["GetFile: node plus parts"]
    P --> S["Search: FTS then node"]
    P --> T["GetThumbnail: thumb_ref then cache file"]
```

File mutations build a [`Tree`](../api/vfs/struct.Tree.html) from `Database::nodes`. `Tree::build` rejects duplicate node ids, a missing or multiple root, a non-folder root, unreachable nodes and duplicate sibling names. The tree produces `VaultOp` values; `commit_ops` writes them to the vault and then applies the record back to the projection. Downloads read the node and its parts from the projection, then fetch parts from their accounts.

### Search

The `node_names` table is FTS5 with the `unicode61` tokenizer. SQL triggers mirror every insert, delete and rename of `nodes` into it. The application never writes the index directly.

A query is split into alphanumeric terms. Each term becomes a prefix term (`"term"*`), and the terms are combined with FTS AND semantics. Results are ordered by `bm25`, then node id. The app rejects a limit of 0 or above 1000; the default is 100. An empty or punctuation-only query returns no hits. Search matches names only, not file contents or paths.

```mermaid
flowchart LR
    INSERT["nodes insert, delete or rename"] --> TRIG["SQL triggers"]
    TRIG --> FTS["node_names FTS5 unicode61"]
    QUERY["query text"] --> TERMS["alphanumeric terms as prefix terms"]
    TERMS --> FTS
    FTS --> RANK["bm25 then node id"]
```

### Journals, markers and recovery

The `journal` table records work that must survive a crash:

| Kind | Written for |
| --- | --- |
| `vault_apply` | One projection operation inside a change record. |
| `rebuild` | A completed projection rebuild. |
| `upload` | A file upload, including the vault-commit phase. |
| `delete` | A file-part deletion. |
| `migration` | Moving file parts between accounts. |
| `password_change` | An envelope password change. |
| `vault_key_rotation` | A Vault Key rotation. |
| `recovery_set_replacement` | Replacing the recovery set. |
| `master_account_move` | Moving the Master role to another account. |

`UnifsApp::recover_interrupted` exposes the recovery pass. It releases reservations whose transaction has no pending journal, rolls completed uploads forward, resolves an upload whose vault commit was in flight by checking whether its record exists in the listing and is the winner, rolls other uploads back, resumes deletes, recovers relocations, and abandons pending `master_account_move` or `recovery_set_replacement` journals by marking them failed. The report counts the storage categories.

```mermaid
flowchart TD
    START["recover_interrupted"] --> ORPHAN["release orphan reservations"]
    ORPHAN --> ROWS["journal rows in created_at order"]
    ROWS --> UP{"applied upload in VaultCommitted or Complete?"}
    UP -- yes --> FWD["roll forward"]
    UP -- no --> KEY{"pending master move or recovery replacement?"}
    KEY -- yes --> ABANDON["release reservations, mark failed"]
    KEY -- no --> PEND{"pending upload, delete or migration?"}
    PEND -- "upload in flight" --> RESOLVE["winner: finish, lost or absent: roll back"]
    PEND -- "other upload" --> ROLL["roll back"]
    PEND -- delete --> DEL["resume delete"]
    PEND -- migration --> MIG["committed: release, else delete copies"]
```

The rotation marker lives in `meta.rotation`, not in a table. It mirrors the open rotation in the vault state. Pending vault operations live in `meta.pending_ops`. Recovery copy lookups live in `meta.recovery_lookups`.

### Launch restore

When `password_at_launch` is false and the key blob is available, the builder restores a session from the projection without contacting the provider. It rebuilds a `SnapshotPayload` from the projection's accounts, nodes, parts, storage config and pending operations, sets the revision to `local_revision`, takes the highest key version in the keyring, and validates it with `VaultState::from_snapshot`. The envelope revision comes from `sync_state`, defaulting to 1.

The restored session is a cache. It starts with an empty applied-log winner map. The next unlock or rebuild replaces it from the provider's snapshot and records.

```mermaid
flowchart TD
    A["password_at_launch false and key blob available"] --> B["rebuild SnapshotPayload from the projection"]
    B --> C["revision = local_revision, highest key version in the keyring"]
    C --> D["VaultState::from_snapshot validates it"]
    D --> E["session restored with an empty applied-log winner map"]
```

## Where it lives in the code

| Crate | Path | Role |
| --- | --- | --- |
| [`db`](../crates/db.md) | `crates/db/src/local_schema.sql` | Local-flavor schema, triggers and FTS table. |
| `db` | `crates/db/src/schema.rs` | Cloud schema versions 1 to 3 and the schema version constant. |
| `db` | `crates/db/src/database/` | Open and migrate, journal, projection reads, meta store, reservations, vault metadata. |
| `db` | `crates/db/src/apply/` | Per-`VaultOp` projection writes and validation. |
| `db` | `crates/db/src/rebuild.rs` | Snapshot-plus-records rebuild. |
| `db` | `crates/db/src/records/` | Account, node and part row mapping. |
| `db` | `crates/db/src/search.rs` | FTS query construction and ranking order. |
| `db` | `crates/db/src/control.rs` | Sync state and byte reservations. |
| `db` | `crates/db/src/model.rs` | [`Projection`](../api/db/struct.Projection.html), [`NodeRow`](../api/db/struct.NodeRow.html), [`SyncState`](../api/db/struct.SyncState.html), [`JournalKind`](../api/db/enum.JournalKind.html), [`JournalState`](../api/db/enum.JournalState.html), [`RotationMarker`](../api/db/struct.RotationMarker.html). |
| `db` | `crates/db/src/error.rs` | Stable error codes and details. |
| [`app`](../crates/app.md) | `crates/app/src/queries/` | Query execution over the projection. |
| `app` | `crates/app/src/files/` | Tree-based mutations, downloads and uploads. |
| `app` | `crates/app/src/state/startup.rs` | Launch restore from the projection. |
| `app` | `crates/app/src/recovery/` | Journal recovery and [`RecoveryReport`](../api/app/struct.RecoveryReport.html). |
| [`vfs`](../crates/vfs.md) | `crates/vfs/src/tree.rs` | In-memory tree built from projection nodes. |
| [`types`](../crates/types.md) | `crates/types/src/records/` | `NodeRecord`, `AccountRecord`, `PartRecord`, `SnapshotPayload`. |
| [`sync`](../crates/sync.md) | `crates/sync/src/projection.rs` | [`ProjectionPort`](../api/sync/trait.ProjectionPort.html); no workspace implementation, and `app` calls `db` directly. |

```mermaid
flowchart TB
    subgraph DB["db crate"]
        SCHEMA["schema.rs and local_schema.sql"]
        DATABASE["database/: open, journal, reads, meta"]
        APPLY["apply/: per-op writes"]
        REBUILD["rebuild.rs"]
        SEARCH["search.rs"]
        RECORDS["records/ and model.rs"]
    end
    subgraph APP["app crate"]
        Q["queries/"]
        FILES["files/"]
        START["state/startup.rs: launch restore"]
        REC["recovery/"]
    end
    VFS["vfs: Tree"]
    TYPES["types: records and SnapshotPayload"]
    Q --> DATABASE
    FILES --> VFS
    VFS --> DATABASE
    START --> DATABASE
    REC --> DATABASE
    APPLY --> DATABASE
    REBUILD --> DATABASE
    SEARCH --> DATABASE
    RECORDS --> DATABASE
    TYPES --> DATABASE
```

## Rules and invariants

- The projection is never authoritative. Any row except device-local state must be derivable from a snapshot plus change records.
- A record is applied only at `revision = local_revision + 1` with `base_revision = local_revision`. The revision never goes backwards.
- One record is one transaction. A failed operation leaves no partial record.
- The device id is fixed per database. A rebuild with a different id is refused.
- The tree has exactly one root, and it is a folder. Every non-root node has a folder parent. Sibling names are unique.
- The applied record stream keeps exactly one account in the Master role.
- Part indices are contiguous from 0. Byte offsets are contiguous from 0, and their sum equals `stored_size_bytes` when that value is known.
- A file part references an existing account; an account with parts cannot be removed.
- The FTS index is maintained by triggers. Application code does not write it.
- A journal row is pending before its effect and applied after it. A pending `vault_apply` row is applied at most once.
- The SQLite schema is versioned. A format change needs a migration and a test that opens existing data.
- Thumbnail bytes live outside the database. The row stores only `thumbs/<node_id>.thumb`.

```mermaid
flowchart TD
    P["projection row"] --> K{"kind?"}
    K -- "vault metadata" --> D["must be derivable from snapshot plus records"]
    K -- "device-local" --> L["not derivable: journals, reservations, sync state, FTS"]
    D --> R["revision = local_revision + 1, one record one transaction"]
    R --> T["tree and parts validated"]
    L --> N["lost when the database file is deleted"]
```

## Limitations and trade-offs

- The projection can be stale by up to one poll interval, and longer while sync is paused or offline. A launch restore can show state that the provider has already moved past, until the next poll applies records or rebuilds.
- A rebuild deletes and reinserts the whole metadata set. It is simple and testable, but its cost grows with the number of nodes, parts and records.
- The `db` crate does not encrypt the SQLite file. Node names, part locations and account identifiers are readable by anything that can read the file; protection depends on the operating system and disk.
- The choice between the cloud and local database flavors is a builder flag. `UnifsAppBuilder::build` checks it against the provider identity: a local database without a local provider factory fails with `app.provider.unsupported`.
- Search covers names only. There is no content index, no stemming, no path search and no fuzzy match; every term must match as a prefix.
- A failed provider delete leaves the file marked `deleting`. Queries hide it, but its row and parts remain, and resuming the delete depends on the journal recovery path.
- `UnifsApp::recover_interrupted` is exposed but not called by `daemon`. Pending upload, delete, migration and relocation journals are therefore recovered by tests and by any host that calls the method, not automatically at launch.
- Thumbnail bytes are a cache outside the database. Clearing the cache leaves rows with `thumb_ref` values that read as missing images until a later write or rebuild restores them.
- Device-local rows are not synced and are lost when the database file is deleted: device id, reservations, command results, recovery acknowledgement and journals. Vault metadata is rebuilt from the provider; the other state is not.
- A launch restore starts the applied log with no winner names, so it cannot detect a late earlier winner at or below the restored revision until a rebuild.
- There is no scheduled integrity check. Externally changed or deleted files are flagged only when a download or other use detects the mismatch.
- There is no recycle bin. A completed delete removes the row; there is no local copy of file bytes to restore.

```mermaid
flowchart TD
    PROJ["projection"] --> GOOD["fast reads, durable journals, structural rules"]
    PROJ --> BAD1["can be stale: one poll interval or longer"]
    PROJ --> BAD2["plaintext SQLite file"]
    PROJ --> BAD3["search covers names only, prefix terms"]
    PROJ --> BAD4["device-local rows are lost with the file"]
    PROJ --> BAD5["recovery pass is host-driven"]
    PROJ --> BAD6["no recycle bin"]
```

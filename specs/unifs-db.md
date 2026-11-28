# unifs-db

Crate specification for the local SQLite projection, journal, reservations, sync state, full-text search, and rebuild. Companion to technical-spec.md sections 3.1, 3.2, 3.3, 4.1, 4.3, 4.4, 8.2, 8.4, 9.1, 9.2, 10.2, 10.5, 11.1, 12.4, 14, and 17 phase 3. Implements blueprint.md 3.5 and 10. The vault remains authoritative; this crate supplies the disposable, rebuildable local copy.

---

## 1. Purpose and boundaries

### 1.1 What this crate does

- Owns the SQLite schema of technical-spec.md 9.1 and 9.2: meta, accounts, nodes, parts, journal, reservations, sync state, and the FTS5 node-name index.
- Implements the single projection mutation `apply(VaultOp)` and its journal guard, so every projection write is preceded by a journal entry in the same transaction (technical-spec.md 9.2; blueprint.md 10.2).
- Implements full rebuild from a snapshot plus ordered change records, producing the same projection as live replay and returning the thumbnail payloads that the cache layer must materialize (technical-spec.md 9.2, 12.4).
- Stores and releases byte reservations for placement, including orphan release against the journal (technical-spec.md 10.5).
- Stores sync state values used by polling and commit verification (technical-spec.md 11.1, 11.4).
- Stores meta values: schema version, vault identifier, device identifier, local revision, storage configuration, pending long-running operations, and the open rotation marker.
- Provides deterministic read models for the virtual filesystem, synchronization, storage, and the message bus.
- Enforces schema constraints: node kind is file or folder, a node's parent exists and is a folder, parts belong to file nodes only, at most one root, at most one master, and one part set per file index.

### 1.2 What this crate must never do

- Read the operating-system clock, generate randomness, open a network connection, touch the credential store, launch a browser, or write thumbnail image files. Time, journal identifiers, and device identifiers are inputs; thumbnail bytes are returned to the caller for cache writing (technical-spec.md 4.1).
- Own the database file path. The path is supplied by the composing crate, which obtains it from `directories` (technical-spec.md 9).
- Hold, derive, log, or return passwords, vault keys, file keys, recovery keys, OAuth tokens, authorization codes, credential blobs, or file contents (technical-spec.md 7.7; blueprint.md 10.1).
- Encode or decode vault containers, snapshots, or change records. Snapshot and change-record payload types come from `unifs-types`; unifs-vault performs container cryptography (technical-spec.md 7.5, 8.2).
- Decide placement, retry, rebase, compaction, or migration policy. Those decisions belong to unifs-storage, unifs-sync, unifs-vault, and unifs-app (technical-spec.md 3.2, 10.1, 11.2, 12.2).
- Construct message-bus DTOs or three-field bus error envelopes (technical-spec.md 4.3, 5).
- Depend on a concrete provider, on a UI crate, or on unifs-testkit outside dev-dependencies (technical-spec.md 3.2).
- Use `unsafe`, or `unwrap`, `expect`, or `panic` outside tests (technical-spec.md 4.1; AGENTS.md).

---

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What crosses the boundary |
| --- | --- | --- |
| Depends on (workspace) | `unifs-types` | `VaultOp`, `SnapshotPayload`, `ChangeRecordHeader`, records, identifiers, scalar revisions, enums, `StorageConfig`, `PendingVaultOpSummary`, and the nine-kind `ErrorKind` (technical-spec.md 3.1; specs/unifs-types.md 2.1) |
| Depends on (workspace) | `unifs-support` | The `ErrorKindOf` trait implemented for this crate's error (specs/unifs-support.md 4.3) |
| Depended on by | `unifs-app` | Construction, adapters for placement reservations, sync state, and query reads (technical-spec.md 3.2 rule 4) |
| Depended on by | `unifs-vfs`, `unifs-storage`, `unifs-sync`, `unifs-media`, `unifs-vault` through traits or `unifs-app` adapters | Projection reads, journal writes, reservations, sync state (technical-spec.md 3.2, 10.2, 10.5, 11) |
| Must not be depended on by | any `unifs-ui-*` | UI isolation rule (technical-spec.md 3.2 rule 2) |

No engine crate depends on this crate directly unless technical-spec.md 3.1 names it. Ports and adapters keep engines independent; `unifs-app` supplies this crate behind their traits.

### 2.2 Parent document sections

| Section | Role in this spec |
| --- | --- |
| technical-spec.md 3.1, 3.2 | Crate responsibility, ports and adapters, dependency rules |
| technical-spec.md 3.3 | Approved external crates |
| technical-spec.md 4.1 | Injected time and randomness; decision logic purity; crash points |
| technical-spec.md 4.3 | Stable error kinds and catalog discipline |
| technical-spec.md 4.4 | Logging and redaction |
| technical-spec.md 8.2 | Snapshot and change-record logical model |
| technical-spec.md 8.4 | Compaction uses snapshots and revisions |
| technical-spec.md 9.1 | Table, column, constraint, and thumbnail-reference model |
| technical-spec.md 9.2 | Journal-first writes, single apply path, rebuild |
| technical-spec.md 10.2 | Upload journal states and commit boundary |
| technical-spec.md 10.5 | Reservations written with the journal and released on commit, rollback, or orphan scan |
| technical-spec.md 11.1, 11.4 | Remote revision, poll time, envelope revision, rebuild after late records |
| technical-spec.md 12.4 | Device recovery rebuild and device identifier creation |
| technical-spec.md 14, 17 phase 3 | Test layers, coverage floor, build order |

Out of scope here: container formats (7), envelope and key schedule (7.2, 7.3, 7.4), vault object naming (8.1), compaction trigger policy (8.4), placement and transfer policy (10.1, 10.3, 10.4), rebase and conflict policy (11.2), migration planning (12.2).

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| Projection | The rows in accounts, nodes, parts, and the FTS index. It is the disposable local image of vault state (technical-spec.md 9.2; blueprint.md 10.2). |
| Journal entry | One row in the journal table. It records an operation identifier, kind, state, payload, and timestamps. |
| Journal guard | The rule that `apply` accepts only a pending journal entry whose payload names the same revision. No projection mutation exists without it. |
| Apply | The only operation that changes the projection. It executes exactly one `VaultOp` after its journal guard passes. |
| Revision | The vault revision carried by the change record that contains the operation (specs/unifs-types.md 5.1, 5.11). |
| Local revision | The highest vault revision applied to this database, stored in meta (technical-spec.md 9.1). |
| Snapshot load | The direct insertion of snapshot rows during rebuild, still preceded by a rebuild journal entry. |
| Rebuild | Clear the projection and control rows, load a snapshot, replay change records, and return thumbnail payloads (technical-spec.md 9.2, 12.4). |
| Reservation | A byte amount held against one account for one journal transaction so placement does not overcommit quota (technical-spec.md 10.1, 10.5). |
| Orphan reservation | A reservation whose journal transaction is absent or no longer pending (technical-spec.md 10.5). |
| Sync state | The cached remote revision, last poll instant, and envelope revision used by polling and commit verification (technical-spec.md 11.1, 11.4). |
| Pending operation | A vault-replicated summary of a long-running structural operation (technical-spec.md 8.5; specs/unifs-types.md 5.9). |
| Rotation marker | The local projection of an open `RotationStarted` sequence, stored in meta because snapshots carry no rotation field. |
| Thumbnail reference | A deterministic relative path such as `thumbs/<node-id>.thumb` stored in nodes; the cache layer owns the directory and the image bytes (technical-spec.md 9.1; blueprint.md 10.3). |
| Projection export | A deterministic read model used to compare a live database with a rebuilt one. It contains no journal, reservation, or cache state. |

---

## 4. Public contract

All write operations take `&mut self`; reads take `&self`. Time enters as `types::Timestamp`; journal entry identifiers and device identifiers are supplied by the caller. Errors are `unifs_db::Error` mapped per section 13.

### 4.1 Lifecycle

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| open | Filesystem path | Database | Parent directory exists; caller owns the path | Foreign keys on; WAL requested for file databases; migrations applied; schema version checked | db.open.failed, db.schema.unsupported, db.schema.migration, db.storage.failed |
| open_in_memory | none | Database | — | Same schema and pragmas as open; no file is created | db.schema.unsupported, db.schema.migration, db.storage.failed |
| initialize_vault | VaultId, DeviceId, StorageConfig | none | Database has no vault identifier | Meta carries vault, device, schema version, storage configuration, an empty pending list, no rotation marker, and local revision zero | db.meta.already_initialized, db.meta.device_mismatch, db.meta.invalid_value, db.projection.constraint |
| rebuild | SnapshotPayload, ordered change records, DeviceId, Timestamp | RebuildOutcome | Snapshot and records pass shape validation; record revisions are contiguous above the snapshot | Projection equals live replay; vault-apply and rebuild journal rows reset while foreign operation journals and reservations survive; device identifier preserved or set; thumbnail payloads returned | section 13 rebuild and projection codes |
| record_command_completion | RequestId, Timestamp | none | — | The identifier is recorded once; repeating changes nothing | db.storage.failed |
| command_completed | RequestId | boolean | — | True when the identifier has a recorded completion | db.storage.failed |

`open` never creates parent directories and never chooses a path. `open_in_memory` is intended for tests and for rebuild staging inside `unifs-app`.

### 4.2 Meta

| Operation | Input | Output | Postconditions |
| --- | --- | --- | --- |
| schema_version | none | u32 | Equals the schema version supported by this crate |
| vault_id | none | optional VaultId | Absent before initialization |
| device_id | none | optional DeviceId | Absent before initialization or rebuild |
| local_revision | none | VaultRevision | Zero before the first apply; never decreases through apply |
| storage_config | none | optional StorageConfig | Decoded from meta; validated |
| pending_ops | none | ordered list of PendingVaultOpSummary | Ordered by operation identifier bytes |
| rotation_marker | none | optional rotation summary | Present exactly while a vault-key rotation sequence is open |

Meta reads never mutate. A stored value that fails decoding or validation returns db.meta.invalid_value with kind Integrity; it is not repaired silently.

### 4.3 Journal

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| append_journal | entry identifier, kind, payload bytes, timestamp | none | Identifier unused | Row stored as pending with equal created and updated timestamps | db.journal.entry_exists, db.projection.value_range |
| mark_journal_failed | entry identifier, timestamp | none | Entry exists and is pending | State becomes failed; updated timestamp advances or equals created | db.journal.entry_missing, db.journal.entry_not_pending |
| journal_entry | entry identifier | optional JournalEntry | — | Exact stored row | db.meta.invalid_value on undecodable payload |
| journal_entries | optional kind filter | ordered list of JournalEntry | — | Ordered by created timestamp then identifier bytes | db.meta.invalid_value |
| apply | revision, VaultOp, journal entry identifier, timestamp | ApplyOutcome | Entry exists, kind is vault-apply, state is pending, payload names the same revision | Projection changed exactly once; entry state applied; updated timestamp set; local revision advanced | journal and projection codes |

`append_journal` exists for operations owned by other crates (upload, delete, migration, key operations). This crate uses it directly for vault-apply and rebuild entries. A journal payload written by another crate is opaque to this crate.

### 4.4 Apply and commit

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| append_vault_op | entry identifier, revision, VaultOp, timestamp | none | Identifier unused | One transaction appends a pending guarded entry without changing the projection | db.journal.entry_exists, db.serialization.encode |
| commit_op | entry identifier, revision, VaultOp, timestamp | ApplyOutcome | Identifier unused | One transaction appends the guarded entry, applies the operation, and marks the entry applied | All apply codes plus db.journal.entry_exists |
| apply_change_record | ChangeRecordHeader, one journal identifier per operation, timestamp | list of ApplyOutcome | Record shape valid; vault identifier matches; revision equals local revision plus one; base revision equals local revision | Every operation applied in order; local revision equals the record revision | db.rebuild.record_sequence, all apply codes |

`commit_op` is the normal live path. `apply` remains public so a caller that already journaled an operation, for example after a restart, can complete it. `apply_change_record` is a convenience for the sync adapter and does not bypass the journal guard.

### 4.5 Projection reads

| Operation | Input | Output | Postconditions |
| --- | --- | --- | --- |
| accounts | none | ordered AccountRecord list | Ordered by account identifier bytes |
| account | AccountId | optional AccountRecord | — |
| nodes | none | ordered NodeRow list | Ordered by node identifier bytes |
| node | NodeId | optional NodeRow | — |
| root_node | none | optional NodeRow | At most one |
| children_of | folder NodeId | ordered NodeRow list | Ordered by name then node identifier bytes |
| parts | file NodeId | ordered PartRecord list | Ordered by part index |
| projection | none | Projection | Deterministic export used for rebuild equality |
| thumbnail_ref | NodeId | optional string | Exact reference stored in nodes |

`NodeRow` pairs a `NodeRecord` with its optional thumbnail reference. The record's `inline_thumbnail` is always absent in read models because the authoritative bytes stay in the vault (technical-spec.md 9.1; blueprint.md 10.3).

### 4.6 Search

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| search | query text, limit | ordered list of SearchHit | — | Only live nodes; prefix match on normalized terms; deterministic order; empty query or zero limit returns an empty list | db.storage.failed |

SearchHit carries node identifier and name. Query normalization and ordering are in section 9.

### 4.7 Reservations

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| reserve | journal entry identifier, AccountId, byte count | none | Journal entry exists and is pending; account exists | One row per transaction and account holds the absolute byte count | db.journal.entry_missing, db.journal.entry_not_pending, db.projection.account_missing |
| release_reservation | journal entry identifier, AccountId | whether a row was removed | — | Row absent; repeating is harmless | — |
| release_transaction | journal entry identifier | removed row count | — | All rows for that transaction absent | — |
| reserved_bytes | AccountId | summed byte count | — | Zero when no row exists | — |
| reservations | none | ordered Reservation list | — | Ordered by transaction identifier bytes then account identifier bytes | — |
| release_orphaned_reservations | none | removed row count | — | Removes rows whose transaction is absent or not pending in the journal | — |

Reservations are written in the same transaction as the journal entry by the adapter that plans an upload (technical-spec.md 10.5). This crate enforces the pending-journal precondition and supplies the orphan sweep.

### 4.8 Sync state

| Operation | Input | Output | Postconditions | Errors |
| --- | --- | --- | --- | --- |
| sync_state | none | SyncState | Each field is optional; absent means unknown | db.meta.invalid_value |
| set_sync_state | SyncState | none | All three rows stored; a `None` field removes its row | db.meta.invalid_value |

`SyncState` carries remote revision, last poll timestamp, and envelope revision. It never carries a key, token, or password.

### 4.9 Projection export

Projection carries vault identifier, local revision, storage configuration, pending operations, accounts, nodes with thumbnail references, and parts. Lists are ordered as in section 4.5 and 7. It deliberately omits the journal, reservations, sync state, and thumbnail bytes. Two databases are projection-equal when their exports compare equal, which is the required rebuild and property-test predicate (technical-spec.md 8.3, 9.2).

---

## 5. Schema

### 5.1 Tables

| Table | Primary key | Columns |
| --- | --- | --- |
| meta | key text | value blob or text; keys: schema_version, vault_id, device_id, local_revision, storage_config, pending_ops, rotation |
| accounts | account_id 16-byte blob | provider text, display_identifier text, status text, role text, total_capacity_bytes integer nullable, used_capacity_bytes integer nullable, provider_references blob |
| nodes | node_id 16-byte blob | parent_id 16-byte blob nullable, kind text, name text, created_at integer, modified_at integer, mime_type text nullable, size_bytes integer nullable, stored_size_bytes integer nullable, encryption_mode text, key_version integer, provider_hash blob nullable, app_hash blob nullable, status text, media_metadata blob nullable, thumb_ref text nullable |
| parts | file_id and part_index | byte_offset integer, byte_length integer, account_id 16-byte blob, provider_object_id text, cloud_object_name text, provider_hash blob nullable, app_hash blob nullable, provider_modified_at text, provider_modified_ms integer nullable, status text |
| journal | operation_id 16-byte blob | kind text, state text, payload blob, created_at integer, updated_at integer |
| reservations | transaction_id and account_id | reserved_bytes integer |
| sync_state | key text | value text; keys: remote_revision, last_poll, envelope_revision |
| command_results | request_id 16-byte blob | completed_at integer |
| node_names | FTS5 virtual table | node identifier unindexed, name tokenized with the unicode61 tokenizer |

### 5.2 Constraints

| Constraint | Rule |
| --- | --- |
| Node kind | kind is exactly `file` or `folder`. |
| Node name | Non-empty; at most 255 scalar values; never `.` or `..`; shape validation from unifs-types is applied before insert. |
| Parent existence | parent_id references nodes.node_id; foreign keys are enabled for every connection. |
| Parent kind | A parent, when present, is a folder. Enforced by before-insert and before-update triggers. |
| Single root | At most one node has no parent; the partial unique index allows one such row. The root is a folder; apply rejects any attempt to create a non-folder root, move the root, or delete the root. |
| File fields | A file has a MIME type and a positive key version; a complete or flagged file has a stored size. A folder has no MIME type and status complete. |
| Modified time | modified_at is not before created_at. |
| Part ownership | Every part's file_id references an existing node whose kind is file. Enforced by the foreign key and a before-insert trigger. |
| Part values | part_index is non-negative; byte_length is positive; byte_offset is non-negative; cloud_object_name is exactly 32 hexadecimal characters; provider_object_id is at most 256 bytes. |
| Part set shape | Within a PartsSet, indices are zero-based and contiguous, offsets are contiguous starting at zero, every part names the same file, and the total length equals the node's stored size when that size is known. |
| Account enums | provider is `gdrive`; status is `active` or `disconnected`; role is `master`, `secondary`, or `backup`. |
| Single master | At most one account has role master; the partial unique index enforces it. |
| Capacities | Stored values are non-negative and fit the signed 64-bit SQLite range. |
| Part status | `pending`, `complete`, `verified`, or `deleting`. |
| Journal state | `pending`, `applied`, or `failed`; updated_at is not before created_at. |
| Reservation | reserved_bytes is non-negative; account_id references an existing account. |
| Hashes | app_hash is exactly 32 bytes; provider_hash is decoded shape-validated with its algorithm. |
| Thumbnail | thumb_ref is either absent or non-empty; inline thumbnail bytes are never stored in the database. |

### 5.3 Encodings

| Value | Column representation |
| --- | --- |
| UUID identifiers | 16-byte blob in wire order (specs/unifs-types.md 5.1) |
| Revisions, counters, sizes, timestamps | signed 64-bit integer; values above the signed range are rejected as db.projection.value_range |
| Enums | exact wire strings from specs/unifs-types.md 5.2 |
| Provider references | CBOR map of text to text |
| Media metadata | CBOR structure |
| Provider hash | CBOR structure carrying algorithm and digest |
| Application hash | 32 raw digest bytes |
| Storage configuration | CBOR structure |
| Pending operations | CBOR list of summaries |
| Rotation marker | CBOR structure carrying scope, starting device, and starting timestamp |
| Cloud object name | 32 lowercase hexadecimal characters |
| Provider modification time | original text plus optional parsed millisecond integer |
| Journal payload | opaque bytes for foreign journal kinds; CBOR revision-and-operation for vault-apply; empty for the rebuild marker |
| Thumbnail reference | relative text of the form `thumbs/<lowercase hyphenated node identifier>.thumb` |

### 5.4 Schema version and migration

The schema is created and upgraded with `rusqlite_migration`, which records the applied version in SQLite's user-version pragma. The same version is mirrored into `meta.schema_version`. A database whose user version or meta version exceeds the supported version, or whose migration fails, returns db.schema.unsupported and is rebuilt by the caller; this crate never tries to repair an incompatible projection (technical-spec.md 9). Version 1 is the original table set; version 2 adds `command_results` (section 5.1).

### 5.5 Indexes and derived state

| Index or trigger | Purpose |
| --- | --- |
| accounts master partial unique index | At most one master |
| nodes single-root partial unique index | At most one root |
| nodes parent-index | Child lookup and cascade delete |
| parts account-index | Account migration and release checks |
| journal state-index | Orphan reservation sweep and recovery scans |
| reservations account-index | Quota accounting |
| node insert, delete, and name-update triggers | Keep the FTS5 index equal to live node names |
| node parent-kind triggers | Parent is a folder |
| part file-kind triggers | Parts belong to files only |

Derived state is never trusted independently: the FTS index is maintained by triggers, and the projection export reads base tables joined with the stored thumbnail reference.

---

## 6. Journal state machine

### 6.1 Entry fields

| Field | Meaning |
| --- | --- |
| operation_id | Caller-supplied UUID, normally the command request identifier; unique |
| kind | vault-apply, rebuild, upload, delete, migration, password-change, vault-key-rotation, recovery-set-replacement, or master-account-move |
| state | pending, applied, or failed |
| payload | Opaque bytes except for the guarded vault-apply encoding |
| created_at | Injected timestamp at append |
| updated_at | Injected timestamp at the last transition; never before created_at |

Only vault-apply and rebuild entries are produced by this crate. The other kinds are stored for the crates that own those workflows; their transition policy remains in those crates (technical-spec.md 7.8, 10.2, 10.6, 12.2, 12.3).

### 6.2 Transitions

| From | Event | To |
| --- | --- | --- |
| absent | append journal | pending |
| pending | guarded apply succeeds | applied |
| pending | caller marks failure | failed |
| pending | caller releases or crashes | remains pending for recovery |
| applied or failed | any further transition | rejected as not pending |

A failed apply leaves the entry pending when the entry was appended earlier, because the transaction containing only the apply rolls back. A failed `commit_op` leaves neither an entry nor a projection change, because append, apply, and the state change share one transaction. This is the crash point tested by interruption between journal append and projection write (technical-spec.md 4.1, 9.2).

### 6.3 Journal guard

The guarded payload decodes to a revision and one VaultOp. `apply` rejects a missing entry, an entry of another kind, an entry that is not pending, and an entry whose decoded revision differs from the argument. The operation is carried in the payload for recovery and audit; the guard binds the revision because nested optional patch fields are not canonical under self-describing CBOR. The guard makes the journal-first rule mechanical rather than a convention (technical-spec.md 9.2; blueprint.md 10.2).

### 6.4 Reservations and the journal

A reservation names a journal entry and is accepted only while that entry is pending. Release happens on commit, rollback, or the startup orphan sweep. The sweep removes reservations whose transaction is absent or no longer pending (technical-spec.md 10.5).

---

## 7. Apply semantics

### 7.1 Common rules

1. The operation passes `validate_shape` before any row is read or written.
2. The apply runs inside one SQLite transaction with the journal guard and the local-revision update.
3. A revision lower than the stored local revision is rejected with Conflict; an equal revision is accepted because one change record contains several operations; a higher revision advances the stored value.
4. Projection failures roll back the operation, the journal state change, and the revision update together.
5. Deletes are idempotent where stated; creates and account insertion are not.
6. Node deletion cascades to descendants and their parts. Account deletion cascades no parts; it is rejected while parts reference the account so migration must complete first.
7. No operation writes thumbnail image bytes; a thumbnail-bearing operation returns the payload for the cache layer.

### 7.2 Operation table

| Operation | Required state | Effect | Errors |
| --- | --- | --- | --- |
| AccountAdded | account identifier unused | Insert the full record | db.projection.account_exists, db.projection.master_exists, db.projection.invalid_op |
| AccountUpdated | account exists; patch non-empty and shape-valid | Apply each present patch field; an inner absent value clears the target | db.projection.account_missing, db.projection.master_exists, db.projection.invalid_op |
| AccountRemoved | optionally exists; no parts reference it | Remove the account; absent is a no-op | db.projection.account_in_use |
| NodeCreated | identifier unused; parent exists and is a folder; non-folder root rejected; second root rejected | Insert the record; derive a thumbnail reference when an inline thumbnail is present | db.projection.node_exists, db.projection.parent_missing, db.projection.parent_not_folder, db.projection.root_exists, db.projection.root_not_folder, db.projection.invalid_op |
| NodeUpdated | node exists; patch non-empty and shape-valid after application | Apply name, times, MIME, sizes, encryption mode, key version, hashes, status, media metadata, and thumbnail changes; kind and parent cannot change | db.projection.node_missing, db.projection.invalid_node, db.projection.invalid_op |
| NodeMoved | node exists and is not the root; new parent exists and is a folder; target is not the node or its descendant | Replace parent | db.projection.node_missing, db.projection.parent_missing, db.projection.parent_not_folder, db.projection.root_move, db.projection.cycle |
| NodeDeleted | node exists or absent; node is not the root | Remove the node, its descendants, and their parts; absent is a no-op | db.projection.root_delete |
| PartsSet | file exists and kind is file; list shape valid; accounts exist | Replace every prior part for the file with the supplied ordered list | db.projection.node_missing, db.projection.not_a_file, db.projection.account_missing, db.projection.parts_shape |
| ThumbnailSet | node exists; bytes within the type bound when present | Set or clear the reference; return bytes when present | db.projection.node_missing, db.thumbnail.too_large |
| ConfigChanged | storage configuration exists; patch non-empty; format version never decreases | Patch encryption default, segment size, and format version in meta | db.meta.uninitialized, db.projection.config_unsupported, db.projection.invalid_op |
| PendingOpSet | summary shape valid | Replace the summary with the same operation identifier or append it | db.projection.invalid_op |
| PendingOpCleared | — | Remove the summary if present; absent is a no-op | — |
| RotationStarted | no rotation open; scope is vault-key | Store the rotation marker with the starting device and apply timestamp | db.projection.rotation_open, db.projection.invalid_op |
| RotationFinished | a rotation is open with the same scope | Clear the rotation marker | db.projection.rotation_missing |

### 7.3 Account patch semantics

For optional capacity fields and provider references, the outer option means "field present in patch" and the inner option means the new value, including explicit absence. For text, status, and role fields, a present value replaces the old value. An update never rewrites a field that the patch omits.

### 7.4 Node rules

- The root is the unique node with no parent. It is always a folder and cannot be moved or deleted.
- Moving a node under its own descendant is rejected before any row changes.
- A node update cannot change kind or parent; those changes use dedicated operations.
- Applying a patch to a node validates the resulting record, so folder status, file MIME, key version, stored size, name, and time rules are enforced by the same shape rules as a fresh record.
- Deleting a folder removes the whole subtree, matching permanent delete (technical-spec.md 10.6).

### 7.5 Parts rules

- A part list is ordered by part index. Indices must be `0..n`, offsets must begin at zero and be contiguous, and every part must name the file in the operation.
- Every account named by a part must exist.
- When the file's stored size is known, the sum of part lengths must equal it. When it is unknown, any list is accepted.
- An empty list clears the parts of a file and is accepted only when no stored size is known or the stored size is zero.
- Replacement is delete-then-insert inside the same transaction; a failure leaves the old list intact.

### 7.6 Configuration, pending operations, and rotation

- Changing the encryption default never re-encrypts existing files; it affects future uploads only (specs/unifs-types.md 8).
- The format version may move only upward; version 1 is the only supported value in this release.
- Pending summaries are keyed by operation identifier and stored in meta as one ordered list.
- A rotation marker is local projection state. Snapshots contain no rotation field, so a rebuild derives the marker from the replayed rotation operations. A rotation may start only when no marker is open; finishing without an open marker is a conflict.

---

## 8. Rebuild

### 8.1 Inputs and validation

- The snapshot passes shape validation, including one master, one root folder, unique identifiers, and thumbnail bounds.
- The snapshot's vault identifier becomes the database vault identifier.
- Change records are supplied in ascending revision order. Each validation requires the same vault identifier, a revision exactly one above the previous revision, a base revision equal to the previous revision, shape-valid header and operations, and a non-empty operation list.
- The supplied device identifier is stored; a different identifier already present is a conflict. This keeps device identity stable across rebuilds (technical-spec.md 12.4).
- A record gap, duplicate revision, or vault mismatch returns db.rebuild.record_sequence and leaves the previous projection untouched.

### 8.2 Steps

1. Begin one transaction.
2. Remove reservations, sync state, journal, parts, nodes, accounts, and the projection meta keys; preserve the schema version and the existing device identifier for comparison.
3. Insert accounts, then the root node, then remaining nodes in an order where every parent precedes its children. A missing parent or a cycle returns db.rebuild.snapshot_invalid.
4. Insert parts per file, applying the same ownership, contiguity, account, and stored-size rules as PartsSet.
5. Store storage configuration, pending operations, the snapshot revision as local revision, and a cleared rotation marker.
6. Write one applied rebuild journal entry with a deterministic identifier derived from the snapshot revision.
7. For every record and every operation, write an applied vault-apply journal entry with a deterministic identifier derived from the revision and operation index, then apply the operation without a second pending transition.
8. Set the local revision to the last applied revision.
9. Commit and return the committed local revision, the applied record count, and thumbnail payloads for live nodes.

Any failure rolls back the whole transaction, so the previous projection survives a failed rebuild.

### 8.3 Determinism

- Accounts, nodes, parts, pending operations, and assets are exported in the orders of section 4.5 and 7.
- Rebuild journal identifiers are pure functions of vault revision and operation index, never random.
- Two rebuilds from the same snapshot, records, device identifier, and timestamp produce equal projection exports and equal thumbnail asset lists.
- A live database that applied the same records through `commit_op` produces the same projection export as a rebuild. Journal, reservation, and sync-state rows are intentionally outside the comparison.

### 8.4 Thumbnail restoration

Rebuild collects inline thumbnail bytes from snapshot nodes, NodeCreated operations, and ThumbnailSet operations. Later replacements overwrite earlier bytes; clearing removes them; nodes deleted later are dropped from the result. The result is ordered by node identifier and contains the deterministic reference and the bytes the cache layer must write. This restores the cache without downloading file content (blueprint.md 10.3; technical-spec.md 12.4).

### 8.5 Rebuild versus live apply

`rebuild` is the only bulk write path. Snapshot insertion is preceded by the rebuild journal entry; record replay uses the same per-operation apply code and the same guarded journal entries as live apply. There is no second projection implementation.

---

## 9. Search

### 9.1 Index

The FTS5 table holds the node identifier as unindexed text and the name with the unicode61 tokenizer. Triggers keep it synchronized on insert, delete, and name update. The index therefore follows cascade deletes and rebuild inserts without separate maintenance code.

### 9.2 Query normalization

The query is split into maximal runs of alphanumeric scalar values. Every other character separates terms. Each term becomes a quoted prefix expression; terms are combined with AND. Quoting prevents FTS operators in user text from changing the query. An empty term list returns an empty result. Matching is case-insensitive through the tokenizer.

### 9.3 Ordering and limit

Results are ordered by FTS rank and then by node identifier bytes so equal-relevance hits are deterministic. The limit is the caller's value; zero returns an empty list. Hiding a node by deletion removes it from results because the join requires a live node row.

---

## 10. Reservations

- A reservation is absolute for one transaction and account, not additive. Re-planning the same transaction replaces its value.
- Reserved bytes are summed per account for placement headroom calculations.
- The transaction identifier is a journal entry identifier, and the entry must be pending when the reservation is written.
- Release removes one row, a whole transaction, or every orphan. The orphan sweep treats absent and non-pending journal entries alike (technical-spec.md 10.5).
- Reservations never reference provider objects, secrets, or file contents.

---

## 11. Meta, sync state, and thumbnail cache

| Concern | Owner | Detail |
| --- | --- | --- |
| Database file path | `unifs-app` via `directories` | Passed to `open`; never stored or chosen here (technical-spec.md 9) |
| WAL mode and foreign keys | This crate | Requested at open; in-memory databases accept the same settings |
| Schema version | This crate | Mirror of the migration version in meta |
| Vault and device identifiers | Caller supplies; this crate stores | Device identity is stable across rebuilds |
| Local revision | This crate | Advances on apply; snapshot revision seeds rebuild |
| Storage configuration and pending operations | Vault-replicated values stored in meta | CBOR; validated on read and write |
| Rotation marker | This crate, derived from replayed operations | Not present in snapshots |
| Sync state | This crate stores; unifs-sync owns the protocol | Remote revision, last poll, envelope revision |
| Thumbnail cache directory and files | `unifs-app` / cache layer | Reference is relative; rebuild returns bytes to write |
| Thumbnail authoritative copy | Vault snapshot | Database never stores the bytes |

No parameter in this table is hard-coded into decision logic; the path, identifiers, revision, configuration, and timestamps arrive as inputs.

---

## 12. Behavior, determinism, and crash points

- Every write uses one SQLite transaction. The connection is a single writer, as required by technical-spec.md 9.
- Reads never take the write transaction and never repair data.
- Opening is idempotent for a supported schema; a second open performs no migration and changes no row.
- Apply is deterministic for the same starting projection, revision, and operation. It uses no clock or randomness.
- Rebuild is deterministic for the same inputs as section 8.3.
- Crash points: between journal append and projection write; between projection write and journal state update; between snapshot load and first record; between records; and between rebuild commit and cache writing. The first two are inside one transaction, so recovery sees either both or neither. A failed rebuild leaves the old projection. A crash after commit but before cache writing is recovered by reading the returned or exported thumbnail references and re-running the cache write; the authoritative bytes remain in the vault.
- No operation sleeps, retries, or schedules. Retry policy belongs to unifs-support and the calling engine (technical-spec.md 10.4).

---

## 13. Errors

### 13.1 Error type

One `thiserror` enum belongs to this crate. It carries a stable code string, one of the nine `unifs-types` kinds, and a static detail token. It never carries row text, node names, display identifiers, thumbnail bytes, provider text, or secrets. `Debug` and `Display` show the code only. The crate implements `unifs_support::ErrorKindOf` for its error.

### 13.2 Catalog

| Code | Kind | Situation |
| --- | --- | --- |
| db.open.failed | Transient | SQLite cannot open the supplied path |
| db.storage.failed | Transient | Other SQLite operational failure |
| db.schema.unsupported | Integrity | Schema or meta version above the supported version, or failed migration |
| db.schema.migration | Bug | Migration setup is internally inconsistent |
| db.meta.uninitialized | Integrity | An operation requires a vault identifier or storage configuration |
| db.meta.already_initialized | Conflict | Initialization attempted on an already initialized database |
| db.meta.device_mismatch | Conflict | Rebuild or initialization supplies a different device identifier |
| db.meta.invalid_value | Integrity | Stored meta, sync, or enum value cannot be decoded or validated |
| db.serialization.encode | Bug | CBOR encoding of a typed value fails |
| db.serialization.decode | Integrity | CBOR decoding of a stored value fails |
| db.journal.entry_missing | Integrity | Apply, failure mark, or reservation names an absent entry |
| db.journal.entry_exists | Conflict | Append reuses an operation identifier |
| db.journal.entry_not_pending | Conflict | Transition or reservation targets a non-pending entry |
| db.journal.kind_mismatch | Integrity | Apply targets a non-vault-apply entry |
| db.journal.payload_mismatch | Integrity | Guarded payload names another revision |
| db.journal.revision_regression | Conflict | Apply revision is below the local revision |
| db.projection.invalid_op | Integrity | Operation shape validation fails |
| db.projection.invalid_node | Integrity | A patched node fails shape or kind rules |
| db.projection.account_exists | Conflict | AccountAdded reuses an identifier |
| db.projection.account_missing | Integrity | Update, part, or reservation names an absent account |
| db.projection.account_in_use | Conflict | Account removal would leave parts referencing it |
| db.projection.node_exists | Conflict | NodeCreated reuses an identifier |
| db.projection.node_missing | Integrity | Update, move, part, or thumbnail names an absent node |
| db.projection.parent_missing | Integrity | Referenced parent is absent |
| db.projection.parent_not_folder | Integrity | Referenced parent is not a folder |
| db.projection.root_exists | Conflict | A second root is created |
| db.projection.root_not_folder | Integrity | A root is not a folder |
| db.projection.root_delete | Integrity | Root deletion attempted |
| db.projection.root_move | Integrity | Root move attempted |
| db.projection.cycle | Integrity | Move would create a cycle |
| db.projection.not_a_file | Integrity | PartsSet targets a non-file node |
| db.projection.parts_shape | Integrity | Indices, offsets, ownership, or total length violate part rules |
| db.projection.master_exists | Conflict | A second master is created |
| db.projection.config_unsupported | Integrity | Configuration version decreases or a value is unsupported |
| db.projection.rotation_open | Conflict | Rotation started while one is open |
| db.projection.rotation_missing | Conflict | Rotation finished without a matching open marker |
| db.projection.constraint | Integrity | A schema constraint other than the checked cases rejects a write |
| db.projection.value_range | Integrity | A stored or supplied integer exceeds the signed 64-bit range |
| db.rebuild.record_sequence | Integrity | Records are out of order, gapped, or from another vault |
| db.rebuild.snapshot_invalid | Integrity | Snapshot graph has a missing parent, cycle, or duplicate row |
| db.thumbnail.too_large | Integrity | Thumbnail payload exceeds the type bound |

### 13.3 Mapping notes

Local projection integrity failures use Integrity because the vault and its replay are untrusted cloud data (technical-spec.md 4.3; specs/unifs-types.md 7.3). Duplicate or state-collision failures use Conflict because retry or rebase may resolve them. Operational SQLite failures use Transient. A bug in this crate's own encoding or migration uses Bug.

---

## 14. Configuration and path ownership

| Parameter | Owner | Notes |
| --- | --- | --- |
| Database path | Calling crate (`unifs-app`) | Passed to `open`; never derived here |
| In-memory versus file | Calling crate | Tests use in-memory |
| Device identifier | Calling crate, from injected randomness | Stored here; never generated here |
| Journal entry identifier | Calling crate, normally the request identifier | Stored here; never generated here for live writes |
| Apply timestamp | Calling crate, from injected clock | Stored in journal only |
| Rebuild timestamp | Calling crate, from injected clock | Stored in rebuild journal entries |
| Local revision | Vault record input | Stored and advanced here |
| Storage configuration | Vault snapshot and ConfigChanged | Stored in meta |
| Sync poll interval | `unifs-support` AppConfig | Read by unifs-sync, not this crate |
| Thumbnail cache path and budget | `unifs-app` and AppConfig | This crate stores only the relative reference |
| Schema version | This crate | Version 1 for this release |

---

## 15. External crates

| Crate | Role in unifs-db | Source |
| --- | --- | --- |
| rusqlite | SQLite connection, statements, transactions, FTS5 schema; bundled SQLite | technical-spec.md 3.3 |
| rusqlite_migration | Schema creation and ordered migrations, user-version tracking | technical-spec.md 3.3 |
| thiserror | The crate error type | technical-spec.md 3.3 |
| serde | Derives for journal payloads and stored structures | technical-spec.md 3.3 |
| ciborium | CBOR for journal payloads, provider references, hashes, media metadata, configuration, pending operations, and rotation markers | technical-spec.md 3.3 |
| unifs-types | Domain types and error kinds | technical-spec.md 3.1 |
| unifs-support | Error-kind trait | technical-spec.md 3.1 |
| proptest | Dev-dependency for replay and rebuild properties | technical-spec.md 3.3 |

No async runtime, HTTP client, zeroize, secrecy, keyring, directories, tracing, or provider crate is added. No dependency outside technical-spec.md 3.3 is used.

---

## 16. Test plan

Ordered micro-features for TDD. Each begins with a failing test, verified for the right reason, and ends with fmt, clippy, nextest, dependency rules, and deny for this crate. Tests use in-memory SQLite and injected times and identifiers.

| Order | Name | Spec section | Layer | Key cases including edges and failures |
| --- | --- | --- | --- | --- |
| 1 | open_and_schema | 4.1, 5.1–5.4 | unit, integration | Fresh in-memory database creates every table, index, trigger, and FTS table; schema version mirrored; second open is idempotent; unsupported version rejected; foreign keys enabled |
| 2 | meta_and_identity | 4.2, 11 | unit | Initialize stores vault, device, config, empty pending list, no rotation, revision zero; duplicate initialization conflicts; different device conflicts; uninitialized reads are absent |
| 3 | journal_append_and_fail | 4.3, 6.1, 6.2 | unit | Append pending with equal timestamps; duplicate identifier conflicts; mark failed; non-pending transition conflicts; filtered ordering |
| 4 | apply_guard | 4.3, 4.4, 6.3, 12 | unit, crash | Apply without entry fails; wrong kind, non-pending, and mismatched revision fail; successful apply marks applied and advances revision; failed apply rolls back both entry state and projection |
| 5 | accounts_apply | 7.2, 7.3 | unit | Add master and secondary; duplicate identifier; update each field including explicit clears; second master conflicts; remove absent account is a no-op; remove account with parts conflicts |
| 6 | node_create | 5.2, 7.2, 7.4 | unit | Root folder; second root conflicts; non-folder root rejected; missing parent; parent is file; duplicate node; tree read order |
| 7 | node_update_move_delete | 7.2, 7.4 | unit | Rename updates search index; status and size patches validate; invalid folder status rejected; move under folder; move into own descendant rejected; move root rejected; delete folder cascades nodes and parts; delete root rejected; delete absent is a no-op |
| 8 | parts_set | 5.2, 7.5 | unit | Parts replace prior list; indices must be contiguous; offsets must be contiguous from zero; foreign file identifier rejected; non-file target rejected; missing account rejected; total length must equal stored size; empty list rules |
| 9 | thumbnail_config_pending_rotation | 4.4, 7.2, 7.6, 8.4 | unit | Thumbnail set returns bytes and reference; clear removes; oversized payload rejected; config patch persists; version decrease rejected; pending set replaces by identifier and clear is idempotent; rotation start, double start, finish, missing finish |
| 10 | search | 4.6, 9 | unit | Prefix match; case folding; multi-term AND; punctuation ignored; FTS operators inert; deterministic rank tie-break; limit; rename and delete remove old hits; empty query and zero limit |
| 11 | reservations | 4.7, 10 | integration | Reserve against pending journal; upsert absolute value; account sum; release one, transaction, and orphan; non-pending and absent journal rejected; unknown account rejected |
| 12 | sync_state | 4.8, 11 | unit | Store and read all fields; absent fields are unknown; clearing; invalid stored value rejected on read |
| 13 | rebuild_snapshot | 8.1–8.4, 12 | integration | Snapshot inserts accounts, parent-before-child nodes, parts, config, pending; root and master preserved; thumbnails returned; local revision seeded; device preserved; missing parent and cycle rejected; failed rebuild preserves prior projection |
| 14 | rebuild_records | 8.1, 8.2, 8.5 | integration | Records must be contiguous and same-vault; replay applies every operation; local revision ends at last record; journal holds rebuild and vault-apply entries; projection equals the snapshot-only case plus records |
| 15 | rebuild_equals_live | 4.9, 8.3, 14 | property | Random valid operation sequences applied live and rebuilt from the same snapshot and records produce equal projection exports and equal thumbnail lists; repeated rebuilds are identical |
| 16 | crash_and_orphans | 6.2, 6.4, 12, 14 | crash, integration | Interrupted commit leaves neither row nor projection change; pending entries survive reads; orphan reservations released on startup; rebuild failure leaves old rows |

Coverage: at least 90% line coverage on apply, journal guard, and rebuild code paths; at least 85% line coverage for the crate overall (technical-spec.md 14).

---

## 17. Fixtures

| Asset | Location | Purpose |
| --- | --- | --- |
| search_queries.txt | crates/unifs-db/tests/fixtures/ | Ordered query and expected-name rows covering prefix, case, punctuation, and multi-term matching |
| schema_objects.txt | crates/unifs-db/tests/fixtures/ | Required table, index, and trigger names for the schema test |
| typed scenario builders | crates/unifs-db/tests/fixtures.rs | Accounts, nodes, parts, snapshot, and change-record builders shared by integration and property tests |
| fixed identifiers | crates/unifs-db/tests/fixtures.rs | Deterministic UUID text values; no random values in assertions |

No binary fixture exists. The database is disposable and no golden bytes belong to this crate.

---

## 18. Done criteria

- Every operation in section 4 is implemented and exported from the library root.
- Every VaultOp variant in specs/unifs-types.md 5.12 has an apply test, including failure cases.
- All 16 micro-features in section 16 were written red first, now pass, and no test was weakened, skipped, or deleted.
- Journal-first is enforced by the guard, and a test proves an apply without a pending matching entry cannot change the projection.
- Rebuild from snapshot plus records equals live replay in unit, integration, and property tests.
- Search, reservation release including orphans, and schema constraints are covered by tests.
- Workspace checks pass: cargo fmt, clippy with warnings denied, nextest for this crate, dependency-rules script, cargo deny.
- No comments or spec citations in code, fixtures, configuration, or scripts; no `unsafe`; no `unwrap`, `expect`, or `panic` outside tests.
- No dependency outside section 15.
- The spec is consistent with blueprint.md, technical-spec.md, specs/unifs-types.md, and specs/unifs-support.md.

---

## 19. Decision log

| Topic | Decision | Source |
| --- | --- | --- |
| Rebuild preservation | Rebuild replaces only vault-apply and rebuild journal rows; storage and key-operation journals and their reservations survive so a restart can resume | technical-spec.md 9.2, 10.5; app durability |
| Master uniqueness | Triggers reject a second master on insert and on a role update, including during rebuild | technical-spec.md 9.1 |
| Rotation marker | Rebuild reconstructs the rotation marker from a pending vault-key-rotation operation so replayed `RotationFinished` records apply | technical-spec.md 11.4 |
| Crate responsibility | Schema, projection, journal, reservations, sync state, search, rebuild | technical-spec.md 3.1, 9 |
| Local storage | SQLite with WAL, bundled FTS5, one writer | technical-spec.md 2, 9 |
| Schema versioning | rusqlite_migration user version mirrored in meta | technical-spec.md 3.3, 9 |
| Extra meta keys | Storage configuration, pending operations, and rotation marker live in meta because technical-spec.md 9.1 lists no dedicated tables | technical-spec.md 8.2, 8.5, 9.1 |
| Journal kinds | This crate owns vault-apply and rebuild; other technical-spec operation kinds are storable for their owning crates | technical-spec.md 7.8, 10.2, 10.6, 12.2 |
| Journal guard | Apply requires a pending entry whose CBOR payload names the same revision; the operation is carried for recovery | technical-spec.md 9.2; blueprint.md 10.2 |
| Journal identifiers | Supplied by the caller for live writes; rebuild derives them from revision and index | technical-spec.md 4.1 |
| Apply revision | Lower revision conflicts, equal revision is allowed within one record, higher revision advances | technical-spec.md 8.2, 9.2 |
| Delete behavior | Idempotent for absent nodes and accounts; folder delete cascades subtree and parts; root delete rejected | technical-spec.md 10.6 |
| Account removal | Rejected while parts reference the account | technical-spec.md 12.2 |
| Part shape | Contiguous indices and offsets; sum equals stored size when known; empty list allowed only for unknown or zero stored size | technical-spec.md 10.1; specs/unifs-types.md 5.8 |
| Thumbnail ownership | Database stores only a deterministic relative reference; rebuild returns bytes for the cache layer | technical-spec.md 9.1; blueprint.md 10.3 |
| Rotation marker | Stored in meta and derived from replayed operations; snapshots have no rotation field | technical-spec.md 8.5, 11.4 |
| Reservations | Absolute per transaction and account; pending journal required; orphan sweep | technical-spec.md 10.5 |
| Search | FTS5 unicode61, quoted prefix terms joined by AND, rank then identifier order | technical-spec.md 9 |
| Rebuild determinism | Deterministic ordering and journal identifiers; journal, reservations, and sync state excluded from equality | technical-spec.md 8.3, 9.2 |
| Error catalog | Local projection failures are Integrity, collisions are Conflict, operational failures are Transient, internal encoding is Bug | technical-spec.md 4.3 |
| Path and clock | Path, time, journal identifiers, and device identifiers are inputs; no OS access here | technical-spec.md 4.1, 9 |
| Dependencies | rusqlite, rusqlite_migration, thiserror, serde, ciborium, proptest, unifs-types, unifs-support only | technical-spec.md 3.3 |
| Test organization | In-memory SQLite, typed fixture builders, unit plus integration plus property plus crash layers | technical-spec.md 14, 17 phase 3 |
| Coverage floor | At least 90% line coverage on apply, guard, and rebuild; at least 85% overall | technical-spec.md 14 |

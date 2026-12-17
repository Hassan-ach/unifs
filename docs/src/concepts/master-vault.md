# Master Vault

## What it is

The Master Vault is the set of encrypted metadata objects that Unifs stores in the Master account. It contains Key Envelope objects, snapshot objects and change record objects in `Unifs/Vault`, plus recovery copies in `Unifs/Recovery`. File content is not part of the vault; file parts live in `Unifs/Data` on the accounts that hold them.

The Master Vault is not the SQLite database. SQLite holds a local projection that is rebuilt from the vault objects.

```mermaid
flowchart TD
    VA["Master Vault"] --> V["Vault: envelopes, snapshots, records"]
    VA --> R["Recovery: recovery copies"]
    VA -. "not" .-> D["Data: file parts"]
    VA -. "not" .-> DB["SQLite projection"]
    V -->|rebuilds| DB
```

## Why the project uses it

Unifs has no metadata server. Every device must be able to reconstruct the full metadata state from cloud objects alone, and several devices write to the same storage without a coordinator.

A single full-metadata object per change would be large and would make concurrent writes overwrite each other. For metadata, the vault uses two object types instead. A change record is small and appends one revision. A snapshot is a full state at one revision and bounds replay. Encryption under keys that exist only in the Key Envelope keeps metadata opaque to the provider. Deterministic object names make listing, comparison and backup mirroring possible without reading content.

```mermaid
flowchart TD
    A["no metadata server, several writers"] --> B["small change records<br/>one revision each"]
    A --> C["snapshots<br/>full state, bound replay"]
    B --> D["replay: snapshot + records"]
    C --> D
    E["untrusted provider"] --> F["encrypt under Key Envelope keys"]
    G["listing and mirroring"] --> H["deterministic object names"]
```

## How it works in Unifs

### Object set

| Object | Name | Folder | Payload |
| --- | --- | --- | --- |
| Key Envelope | `envelope-<20-digit envelope revision>` | `Unifs/Vault` | Versioned Vault Keys and File Keys, sealed under a password-derived key |
| Snapshot | `snapshot-<20-digit vault revision>` | `Unifs/Vault` | Full metadata state at that vault revision |
| Change record | `change-<20-digit vault revision>-<8 lowercase hex>` | `Unifs/Vault` | One base revision and an operation list |
| Recovery copy | `<32 lowercase hex lookup>` | `Unifs/Recovery` | The same key lists, sealed under one recovery key |

Revisions are zero-padded to 20 decimal digits, so lexicographic order equals numeric order. The 8 hex digits are a random 4-byte suffix. The suffix lets several devices publish different records at the same revision without using the same object name. The 32 hex digits of a recovery copy are an HKDF-SHA256 lookup derived from the recovery key.

The first envelope and the first snapshot of a new vault are `envelope-00000000000000000001` and `snapshot-00000000000000000000`.

```mermaid
flowchart LR
    E["Key Envelope<br/>envelope-N"] --> K["Vault Key + File Keys"]
    S["Snapshot<br/>snapshot-R"] --> M["Full metadata state at R"]
    C["Change record<br/>change-R-suffix"] --> R2["base revision + operations"]
    S -->|"replay records above R"| C
    RC["Recovery copy<br/>32 hex"] --> K
```

A vault normally has one current envelope, one or more snapshots, zero or more change records above the newest snapshot, and five recovery copies. Fewer recovery copies are possible after a deletion or a failed upload.

### Two revisions

A **vault revision** is the position of a metadata state in the snapshot-and-record sequence. It starts at 0 with the creation snapshot and rises by one for every accepted change record.

An **envelope revision** counts writes of the Key Envelope. It starts at 1 at creation and rises by one for a password change or a recovery unlock. A Vault Key rotation writes a dual-key envelope and then a single-key envelope, so it raises the envelope revision by two. It is independent of the vault revision.

A **key version** identifies one key in the envelope. Vault objects use the Vault Key version; file objects use the File Key version. New vaults start at version 1.

```mermaid
flowchart LR
    subgraph vault_revision["vault revision (snapshots and records)"]
        V0["0 creation snapshot"] --> V1["1 record"] --> V2["2 record"] --> V3["3 record"]
    end
    subgraph envelope_revision["envelope revision (Key Envelope writes)"]
        E1["1 create"] --> E2["2 password change"] --> E3["3 rotation dual key"] --> E4["4 rotation single key"]
    end
```

The two counters move independently: a record advances the vault revision, and an envelope write advances the envelope revision.

### Snapshot payload

The snapshot payload has these fields:

| Field | Content |
| --- | --- |
| `vault_id` | 16-byte vault identifier |
| `format_version` | Vault format, currently 1 |
| `revision` | Vault revision of this state |
| `vault_key_version` | Key version used to encrypt this snapshot |
| `created_at` | Creation time |
| `accounts` | Account records, including exactly one `Master` |
| `nodes` | Folder and file records |
| `parts` | Part records for file content |
| `storage_config` | Format version, default encryption mode, container segment size |
| `pending_ops` | In-flight multi-step operations |

A snapshot is complete. It carries every account, node, part and pending operation; it is not a delta against an earlier snapshot.

The node set forms one tree with one root folder. At creation the root has the nil UUID and the name `Unifs`. Part records point at file nodes and accounts, and their indices are contiguous from zero for each file.

### Change record payload

A change record has a vault id, a revision, a base revision, the device id, a creation time and a non-empty operation list. Validation requires `base_revision < revision`. Replay requires `revision == current + 1` and `base_revision == current`.

The operations are:

| Group | Operations |
| --- | --- |
| Accounts | `AccountAdded`, `AccountUpdated`, `AccountRemoved` |
| Nodes | `NodeCreated`, `NodeUpdated`, `NodeMoved`, `NodeDeleted` |
| File data | `PartsSet`, `ThumbnailSet` |
| Configuration | `ConfigChanged` |
| Pending work and rotation | `PendingOpSet`, `PendingOpCleared`, `RotationStarted`, `RotationFinished` |

Operations apply in list order. Some invariants are checked at the end of the whole record, so one record can move the Master role between accounts or start a rotation and add its pending summary in one step.

### Stored form

Both object kinds use the same pipeline:

```text
payload -> canonical CBOR -> zstd -> segmented AEAD container -> object bytes
```

Canonical CBOR sorts every map by key bytes. Text keys sort by their UTF-8 bytes; arrays keep their order, which preserves operation order. Encoding is deterministic, so equal payloads produce equal plaintext.

Decoding scans the CBOR structure before deserialization. The scan rejects nesting deeper than 64, more than 1,000,000 items, and trailing bytes. Unknown top-level fields are accepted.

Compression is zstd at a level from 1 to 22. The workspace default is 3.

The container header is 57 bytes:

| Field | Size | Value |
| --- | --- | --- |
| Magic | 4 | `UNFC` |
| Container version | 1 | 1 |
| Content type | 1 | 1 file, 2 snapshot, 3 change record |
| Key version | 4 | Big-endian `u32`, non-zero |
| Segment size | 4 | Big-endian `u32`, 1 to 16,777,216 |
| Binding id | 16 | Vault id bytes |
| Binding number | 8 | Vault revision, big-endian `u64` |
| Nonce prefix | 19 | Random bytes |

The body is split into segments of the declared plaintext size. Each segment is sealed separately and carries a 16-byte authentication tag. The workspace default segment size is 1,048,576 bytes.

Decoding checks the content type, the binding id and the binding number before decryption. A change record also has its expected key version checked before decryption. After decryption, decompression is bounded by `vault.decode_limit_bytes`; the default is 134,217,728 bytes. The payload must then agree with the object name on revision and with the header on vault id; a snapshot also compares its payload key version with the header, while a change record's key version is checked before decryption.

### Commit

`commit_ops` in `crates/app/src/commit.rs` writes one change record:

```mermaid
flowchart TD
    A["operations to commit"] --> B["apply contiguous newer records<br/>rebase pending ops"]
    B --> C["build record at current + 1<br/>base = current, random suffix"]
    C --> D["encode under the session Vault Key"]
    D --> E["upload"]
    E --> F{"newest snapshot uses<br/>a newer Vault Key?"}
    F -- yes, key held --> G["delete, re-encode under the newer key, upload"]
    F -- yes, key missing --> H["app.sync.stale_key"]
    F -- no --> I["resolve the revision race"]
    G --> I
    I -- won --> J["apply locally"]
    I -- lost --> K["delete loser, apply winner,<br/>rebase, retry"]
    K --> B
```

1. Refuse an empty operation list or a paused sync state.
2. Load the key list and the vault store on the Master account.
3. Apply any contiguous newer change records, rebasing the pending operations against each one.
4. Build the next record at `current revision + 1`, with `base_revision = current revision`, a new random suffix, the device id and the current time.
5. Encode it under the current Vault Key version and check the object size.
6. Upload the object.
7. Compare the published key version with the key version of the newest snapshot (the newest envelope supplies the revision context). If another device rotated first, delete the uploaded object and re-encode under the newer Vault Key. If that key is unavailable, return `app.sync.stale_key`.
8. Resolve the revision race. The winner at one revision is the record with the earliest provider creation time, then the smallest 4-byte suffix, then the smallest provider object id.
9. On a win, apply the record locally. On a loss, delete the losing object, apply the winner, rebase and retry.
10. Mark backup and compaction due. The maintenance pass that runs after the command mirrors to the Backup account and runs compaction. Neither failure fails the command.

### Replay and rebuild

Replay starts from a snapshot and applies the winning record at each following revision. Each record must extend the state by exactly one revision and name the current revision as its base. There is no gap repair: a missing record stops the replay and reports a mismatch or a truncated rebuild.

The local projection is rebuilt in one SQLite transaction from the snapshot and the applied records. `crates/db/src/rebuild.rs` clears the account, node, sync and apply/rebuild journal rows, keeps reservations that reference accounts still present in the snapshot, writes the vault id, device id, storage config, pending operations and rotation marker, inserts the tree breadth-first, and replays each operation into the projection.

### Compaction

Compaction keeps replay bounded. The planner is pure and lives in `crates/vault/src/compaction.rs`. The execution path is `crates/app/src/compaction.rs` (`prepare`, `run`, `finish`).

```mermaid
flowchart TD
    A["after a commit"] --> B{"rotation open?"}
    B -- yes --> Z["skip"]
    B -- no --> C{"no snapshot and revision above 0,<br/>or 100+ active records,<br/>or newest snapshot 7 days old,<br/>or snapshot at live revision with records?"}
    C -- no --> Z
    C -- yes --> D["plan at the live revision"]
    D --> E["write snapshot if missing"]
    E --> F["verify size, checksum, re-download and decode"]
    F --> G["delete planned records and old snapshots"]
```

The policy has three parameters:

| Parameter | Default | Meaning |
| --- | --- | --- |
| `compaction.max_records` | 100 | Active records that trigger a snapshot |
| `compaction.max_age` | 604,800,000 ms (7 days) | Age of the newest snapshot that triggers a snapshot |
| `compaction.keep_snapshots` | 3 | Snapshots kept, including the planned target |

Compaction is planned when any of these holds:

- no snapshot exists and the live revision is above zero;
- the number of active records above the newest snapshot is at least `max_records`;
- the newest snapshot is at least `max_age` old and at least one active record exists;
- a snapshot already exists at the live revision and records remain, which only cleans up.

The plan writes a snapshot at the live revision unless one already exists there. It deletes every supplied record name at or below the live revision (the caller supplies only the winning record name per revision) and keeps the three newest snapshot names. Execution writes the snapshot, verifies its stored size and any provider checksum, downloads it again and decodes it, then deletes the listed records and old snapshots. When the target snapshot already exists, it downloads and decodes that one before deleting anything.

Compaction does not run while a rotation is open. It also runs inline after a commit, not as a separate background job.

### Mirror

After a commit, creation, rotation, migration or Master move, `crates/app/src/backup.rs` (`prepare`, `run`, `finish`) copies the Master Vault object set to the account that holds the `Backup` role. `plan_mirror` compares names only: `copy` is master minus backup, `delete` is backup minus master. A mirror failure sets `backup_behind`; the command still succeeds.

## Where it lives in the code

| Concern | Path | Crate |
| --- | --- | --- |
| Snapshot, change record and operation types | `crates/types/src/records/snapshot.rs`, `crates/types/src/change_record.rs`, `crates/types/src/vault_op.rs` | [types](../crates/types.md) |
| Object names | `crates/vault/src/names.rs` | [vault](../crates/vault.md) |
| Payload CBOR and stored object codec | `crates/vault/src/payload.rs`, `crates/vault/src/cbor.rs`, `crates/vault/src/stored.rs` | [vault](../crates/vault.md) |
| Replay and state invariants | `crates/vault/src/state/` | [vault](../crates/vault.md) |
| Compaction and mirror planning | `crates/vault/src/compaction.rs`, `crates/vault/src/mirror.rs` | [vault](../crates/vault.md) |
| Container and compression | `crates/crypto/src/container/`, `crates/crypto/src/compress.rs` | [crypto](../crates/crypto.md) |
| Commit path | `crates/app/src/commit.rs` | [app](../crates/app.md) |
| Compaction execution | `crates/app/src/compaction.rs` | [app](../crates/app.md) |
| Mirror execution | `crates/app/src/backup.rs` | [app](../crates/app.md) |
| Object listing and download | `crates/app/src/objects.rs` | [app](../crates/app.md) |
| Local projection rebuild | `crates/db/src/rebuild.rs`, `crates/db/src/database/reservations.rs` | [db](../crates/db.md) |
| Revision winner and polling | `crates/sync/src/revision.rs`, `crates/sync/src/polling.rs` | [sync](../crates/sync.md) |
| Storage folders | `crates/provider-gdrive/src/provider/mod.rs`, `crates/provider-gdrive/src/config.rs` | [provider-gdrive](../crates/provider-gdrive.md) |

Key API items:

| Item | Rustdoc |
| --- | --- |
| `SnapshotPayload` | [struct.SnapshotPayload.html](../api/types/struct.SnapshotPayload.html) |
| `ChangeRecordHeader` | [struct.ChangeRecordHeader.html](../api/types/struct.ChangeRecordHeader.html) |
| `VaultOp` | [enum.VaultOp.html](../api/types/enum.VaultOp.html) |
| `VaultState`, `replay` | [struct.VaultState.html](../api/vault/struct.VaultState.html), [fn.replay.html](../api/vault/fn.replay.html) |
| `SnapshotObjectName`, `ChangeRecordName`, `EnvelopeObjectName` | [struct.SnapshotObjectName.html](../api/vault/struct.SnapshotObjectName.html), [struct.ChangeRecordName.html](../api/vault/struct.ChangeRecordName.html), [struct.EnvelopeObjectName.html](../api/vault/struct.EnvelopeObjectName.html) |
| `VaultObjectName` | [enum.VaultObjectName.html](../api/vault/enum.VaultObjectName.html) |
| `CompactionPolicy`, `plan_compaction` | [struct.CompactionPolicy.html](../api/vault/struct.CompactionPolicy.html), [fn.plan_compaction.html](../api/vault/fn.plan_compaction.html) |
| `plan_mirror`, `MirrorPlan` | [fn.plan_mirror.html](../api/vault/fn.plan_mirror.html), [struct.MirrorPlan.html](../api/vault/struct.MirrorPlan.html) |
| `ContainerHeader`, `ContainerContentType` | [struct.ContainerHeader.html](../api/crypto/struct.ContainerHeader.html), [enum.ContainerContentType.html](../api/crypto/enum.ContainerContentType.html) |
| `compress_vault_object`, `decompress_vault_object` | [fn.compress_vault_object.html](../api/crypto/fn.compress_vault_object.html), [fn.decompress_vault_object.html](../api/crypto/fn.decompress_vault_object.html) |

The key files that make recovery copies and envelopes are described in [key hierarchy](key-hierarchy.md) and [recovery keys](recovery-keys.md). The commit race is described further in [sync protocol](sync-protocol.md).

```mermaid
flowchart TD
    T["types<br/>snapshot, record, VaultOp"] --> V["vault<br/>names, payload, state"]
    C["crypto<br/>container, compression"] --> V
    V --> A["app<br/>commit, compaction, mirror"]
    A --> D["db<br/>projection rebuild"]
    A --> S["sync<br/>revision winner, polling"]
```

## Rules and invariants

- Every state has exactly one account with role `Master`.
- Every state has exactly one root node: a folder with no parent.
- A change record extends the current vault revision by exactly one and names that revision as its base. An empty operation list is invalid.
- Replay applies records in revision order. A gap stops replay; it is never skipped.
- One record wins at each vault revision. A losing object is deleted when the race is resolved, and it is never applied.
- A snapshot payload is a full state, and its `revision` equals the revision in its object name.
- One snapshot is written per vault revision. The snapshot payload's `vault_key_version` equals the key version in its container header.
- A container's content type, binding id and binding number are checked before decryption. A change record's key version is checked before decryption.
- Payloads are canonical CBOR, zstd-compressed and encrypted. Plaintext metadata is never uploaded.
- Decode limits and object size limits are enforced before any payload is decoded. The default limits are 128 MiB decompressed and 256 MiB stored.
- The local projection is derived state. It can be dropped and rebuilt from the vault objects.
- Compaction writes and verifies the new snapshot before it deletes any record. It never runs while a rotation is open.
- The mirror compares names, not content. It never makes the Backup account authoritative.
- Vault revisions, object names, payload revisions and container bindings must all describe the same revision.

```mermaid
flowchart TD
    R["change record"] --> A{"base == current?"}
    A -- no --> X["reject or stop replay"]
    A -- yes --> B{"revision == current + 1?"}
    B -- no --> X
    B -- yes --> C{"winner at this revision?"}
    C -- no --> D["delete loser, apply winner"]
    D --> G
    C -- yes --> E["apply operations in list order"]
    E --> F{"end-of-record invariants hold?"}
    F -- no --> X
    F -- yes --> G["state at revision + 1"]
```

## Limitations and trade-offs

- Each snapshot repeats the full metadata state. Snapshot size and write cost grow with the number of accounts, nodes, parts and inline thumbnails. This is accepted to keep restore independent of record history.
- A snapshot is compressed and encrypted as one object in memory. The default limits are 128 MiB decompressed and 256 MiB stored. Larger metadata fails instead of streaming.
- Every commit lists the whole vault folder to find records at the next revision. Listing uses 1000 objects per page and caps at 10,000 pages.
- Compaction keeps three snapshots by default. A device that stays offline beyond that retention and misses deleted records must rebuild from the newest snapshot.
- Race resolution uses provider creation time, then the random suffix, then the provider object id. It is deterministic for the listed objects but depends on provider timestamps rather than a logical clock.
- The mirror is name-based and best-effort. Two objects with the same name and different bytes produce an empty mirror plan. A mirror failure sets `backup_behind` and is otherwise invisible to the command.
- The Master account is the only vault location read when the vault id is known. Losing access to it blocks unlock even if the Backup account holds a mirror.
- Compaction runs inline after a commit on the single command worker. A slow snapshot delays other commands.
- There is no snapshot deduplication, delta snapshot or partial snapshot write.
- Vault metadata is stored under one account role. There is no quorum, lease or server-side lock; concurrent writers rely on revision races and rebase.
- The local projection is not validated against the vault on every start. It is trusted at launch and checked only when a rebuild or a poll detects a newer state.

```mermaid
flowchart TD
    A["vault design"] --> B["guarantees"]
    A --> C["does not guarantee"]
    B --> B1["replay from a snapshot plus records"]
    B --> B2["one deterministic winner per revision"]
    C --> C1["bounded snapshot size"]
    C --> C2["an offline device can always replay"]
    C --> C3["access without the Master account"]
    C --> C4["a mirror of same-name changed bytes"]
```

See [local projection](local-projection.md) for the SQLite side, [integrity](integrity.md) for verification layers, and [configuration](configuration.md) for the limits and policy values.

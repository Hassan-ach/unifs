# unifs-vault

Crate specification for cloud object naming, snapshot and change-record payloads, the compressed container envelope around vault objects, live-state replay, compaction planning, pending-operation summaries, and backup mirror plans. Companion to technical-spec.md sections 3.1, 3.2, 3.3, 4.1, 4.3, 4.4, 4.5, 7.3 through 7.5, 8.1 through 8.6, 9, 11.1, 11.3, 11.4, 14 and 17 phase 3, and blueprint.md sections 4.4 through 4.8, 6, 8, 11.1, 11.3 and 13.4.

---

## 1. Purpose and boundaries

### 1.1 What this crate does

- Defines the structural cloud object names of technical-spec.md 8.1: envelope, snapshot and change-record names, including strict parsing, revision digit rules and the random change-record suffix.
- Encodes and decodes the snapshot payload and the change-record payload of technical-spec.md 8.2 as canonical CBOR, compressed with zstd and wrapped in the `unifs-crypto` segmented container of technical-spec.md 7.5.
- Enforces that a decoded object's container content type, binding vault ID, binding revision and key version match the object name and the caller's expectation, so a valid object cannot be substituted for another.
- Validates revision and base-revision rules across a snapshot plus an ordered change log, and replays operations into a live vault state.
- Defines the local shape of the live state produced by replay and emits a canonical snapshot payload from it.
- Plans compaction of technical-spec.md 8.4, including its triggers, record and snapshot deletion sets, and the harmless duplicate that two devices produce when they compact the same revision.
- Maintains the long-running pending-operation summary of technical-spec.md 8.5, pairs rotation start and finish markers, and answers the rotation guard of technical-spec.md 11.4.
- Produces the backup mirror and deletion plan of technical-spec.md 8.6 as a pure name-set difference.
- Maps every failure to the stable error model of technical-spec.md 4.3.

### 1.2 What this crate must never do

- Perform I/O: no network, filesystem, database, credential store, browser, OS clock or OS CSPRNG. Time and randomness arrive as parameters; the clock adapter and the release RNG live in `unifs-app` (technical-spec.md 4.1; AGENTS.md).
- Access a provider, construct provider object IDs, or decide placement, transport or retry (technical-spec.md 3.2, 6, 10).
- Own the local SQLite projection, the local journal or the upload pipeline (technical-spec.md 9, 10).
- Seal or open the password envelope, derive keys, generate recovery keys or define key-operation journals (technical-spec.md 7.2 through 7.8; specs/unifs-crypto.md).
- Define the vault domain records or the `VaultOp` variant set; those are owned by `unifs-types` (specs/unifs-types.md 5).
- Resolve synchronization conflicts, rebase operations, poll providers or choose between duplicate same-revision records; that is `unifs-sync` (technical-spec.md 11.1, 11.2).
- Hold or log keys, passwords, recovery keys, tokens, plaintext file contents, or local filesystem paths (technical-spec.md 4.4; blueprint.md 6.3).
- Use `unsafe`, `unwrap`, `expect` or `panic` outside tests (AGENTS.md; technical-spec.md 4.1).
- Change a binary layout, name form, golden byte sequence or stable error code without a specification change.

---

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What crosses the boundary |
| --- | --- | --- |
| Depends on (workspace) | `unifs-types` | `SnapshotPayload`, `ChangeRecordHeader`, every `VaultOp` and record type, IDs, revisions, `StorageConfig`, `ValidateShape`, `ErrorKind` |
| Depends on (workspace) | `unifs-support` | `Rng`, the error-kind trait, `AppConfig` accessors consumed by callers |
| Depends on (workspace) | `unifs-crypto` | `SecretKey`, container header and seal/open, zstd compression, no envelope or recovery surface |
| Depended on by | `unifs-db` | Snapshot decode and replay for projection rebuild (technical-spec.md 9.2) |
| Depended on by | `unifs-sync` | Object names, encode/decode, revision rules, compaction plan, rotation guard, mirror plan (technical-spec.md 11) |
| Depended on by | `unifs-app` | Composition of the above |
| Must not depend on | any `unifs-provider-*`, `unifs-ui-*`, `unifs-db`, `unifs-storage`, `unifs-sync`, `unifs-testkit` | technical-spec.md 3.2; test helpers stay in dev-dependencies |

### 2.2 Parent document sections

| Section | Role in this spec |
| --- | --- |
| technical-spec.md 3.1, 3.2 | Responsibility row and dependency rules |
| technical-spec.md 3.3 | Approved external crates |
| technical-spec.md 4.1 | Injected time and randomness; pure decision logic; no panicking |
| technical-spec.md 4.3, 4.4 | Stable error kinds; logging and redaction bans |
| technical-spec.md 4.5 | Compaction, compression and segment defaults |
| technical-spec.md 7.3 through 7.5 | Container format, binding rules, compression |
| technical-spec.md 8.1 through 8.6 | Names, encoding, operations, compaction, pending operations, backup |
| technical-spec.md 9.2 | Rebuild by snapshot plus replay |
| technical-spec.md 11.1, 11.3, 11.4 | Revisions, commit verification, rotation guard |
| technical-spec.md 14, 17 phase 3 | Test layers, coverage floor and build order |
| blueprint.md 4.4 through 4.8, 6, 8, 11.1, 13.4 | Vault contents, versioning, snapshots, compaction, corruption fallback |

Out of scope here: the bus (5), provider contract (6), envelope and key formats (7.2, 7.3, 7.6 through 7.8), SQLite schema (9.1), placement and transport (10), conflict resolution and rebase (11.2), account lifecycle flows (12).

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| Vault object | An envelope, snapshot or change record stored under a structural name in the vault location (technical-spec.md 8.1) |
| Envelope object name | `envelope-` followed by the envelope revision as 20 zero-padded decimal digits |
| Snapshot object name | `snapshot-` followed by the vault revision as 20 zero-padded decimal digits |
| Change-record object name | `change-` followed by the vault revision as 20 zero-padded decimal digits, a hyphen, and 8 lowercase hexadecimal suffix digits |
| Recovery-copy object name | The 32 lowercase hexadecimal lookup ID of a recovery copy; used by mirror plans only, never decoded here |
| Canonical CBOR | CBOR whose map keys are sorted by UTF-8 byte order of the text key, arrays keep their order, and the encoder emits definite lengths only |
| Logical payload | The CBOR bytes of a snapshot or change record before compression and container sealing |
| Stored object | The container bytes of a vault object after zstd compression and sealing |
| Live state | In-memory vault state produced from a snapshot and a contiguous run of change records |
| Replay | Applying change records in revision order to a live state |
| Base revision | The revision a change record was built on; the record claims the next revision |
| Compaction | Writing a snapshot at the live revision, then deleting folded change records and older snapshots |
| Pending operation | A long-running structural operation recorded in the vault for multi-device recovery (technical-spec.md 8.5) |
| Rotation marker | A `RotationStarted` or `RotationFinished` operation that brackets a Vault Key rotation in the log |
| Mirror plan | The set of vault objects to copy to, or delete from, the backup location (technical-spec.md 8.6) |
| Decode limit | Caller-supplied maximum plaintext size accepted from an untrusted compressed object |

---

## 4. Public contract

All operations are pure except where an injected `Rng` is advanced. Errors are `vault::Error` mapped per section 7. No operation performs I/O or reads a clock.

### 4.1 Object names

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| Envelope name from revision | `EnvelopeRevision` | Envelope object name | — | Text is exactly 29 characters; revision is 20 zero-padded decimal digits | — |
| Envelope name parse | Text | Envelope object name | — | Prefix, digit count and u64 range verified | vault.name.unknown, vault.name.revision |
| Snapshot name from revision | `VaultRevision` | Snapshot object name | — | Text is exactly 29 characters; revision is 20 zero-padded decimal digits | — |
| Snapshot name parse | Text | Snapshot object name | — | Same rules | vault.name.unknown, vault.name.revision |
| Change name from revision and RNG | `VaultRevision`, `Rng` | Change object name | — | Draws 4 random bytes, renders 8 lowercase hexadecimal digits, text is exactly 38 characters | vault.rng.entropy_unavailable |
| Change name from parts | `VaultRevision`, 4 suffix bytes | Change object name | — | Same rendering without randomness | — |
| Change name parse | Text | Change object name | — | Prefix, 20 digits and exactly 8 lowercase hexadecimal suffix digits verified | vault.name.unknown, vault.name.revision, vault.name.suffix |
| Vault object name parse | Text | Tagged envelope, snapshot, change or recovery-copy name | — | Dispatches on prefix; a bare 32-hex string is a recovery-copy name | vault.name.unknown, vault.name.revision, vault.name.suffix |
| Revision accessor | Any object name | The revision it carries | — | Pure | — |
| Suffix accessor | Change object name | 8 lowercase hexadecimal digits | — | Pure; ordering uses the 4 raw bytes | — |
| Display | Any object name | Exact cloud name | — | Round-trips through parse | — |

Name ordering is total: envelope, snapshot and change names order by revision; change names with equal revision order by suffix bytes. This supports the same-revision tie-break of technical-spec.md 11.1 without defining the winner.

### 4.2 Logical payload encoding

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| Encode snapshot payload | `SnapshotPayload` | Canonical CBOR bytes | Shape valid | Every map, including nested maps, has text keys sorted by UTF-8 byte order; arrays preserve order; no trailing bytes | the originating types shape code, vault.integrity.cbor |
| Decode snapshot payload | CBOR bytes | `SnapshotPayload` | — | Structural scan passes, exactly one item, depth and item limits respected, shape valid; map order and unknown fields are accepted | vault.integrity.cbor, vault.integrity.cbor_structure, vault.integrity.cbor_depth, vault.integrity.cbor_limit, vault.integrity.trailing, the originating types shape code |
| Encode change-record payload | `ChangeRecordHeader` | Canonical CBOR bytes | Shape valid | Same canonical rules | the originating types shape code, vault.integrity.cbor |
| Decode change-record payload | CBOR bytes | `ChangeRecordHeader` | — | Same scan and shape rules | same as snapshot decode |

The canonical encoder converts the value to a CBOR value tree, sorts every map, and only then writes bytes. This removes `HashMap` iteration order from the output and makes equal logical states encode to equal logical payloads.

### 4.3 Stored object encoding

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| Encode snapshot | Snapshot name, `SnapshotPayload`, `SecretKey`, encode options, `Rng` | Container bytes | Name revision equals payload revision; shape valid; options inside format bounds | Logical payload compressed at the configured zstd level; container type 2; binding ID is the vault ID; binding number is the revision; key version is the payload key version | vault.encode.revision, the originating types shape code, vault.integrity.cbor, all crypto container and compression errors |
| Decode snapshot | `SecretKey`, expected vault ID, snapshot name, bytes, decode limit | `SnapshotPayload` | Decode limit positive | Container header, authentication, content type, binding ID, binding number and key version checked; decompression bounded; payload vault ID and revision equal the expectations; shape valid | vault.decode.limit, vault.integrity.content_type, vault.integrity.key_version, vault.integrity.vault_id, vault.integrity.revision, all crypto and logical payload errors |
| Encode change record | Change name, `ChangeRecordHeader`, `SecretKey`, `KeyVersion`, encode options, `Rng` | Container bytes | Name revision equals record revision; shape valid; key version non-zero | Logical payload compressed; container type 3; binding ID is the vault ID; binding number is the revision | vault.encode.revision, the originating types shape code, vault.integrity.cbor, all crypto container and compression errors |
| Decode change record | `SecretKey`, expected `KeyVersion`, expected vault ID, change name, bytes, decode limit | `ChangeRecordHeader` | Decode limit positive | Same checks as snapshot; header key version equals the caller's version; payload vault ID and revision equal the expectations; shape valid | same as snapshot decode |

Encode options carry the container segment size from the vault's `StorageConfig` and the zstd level from `AppConfig`; the crate has no defaults of its own. The decode limit is supplied by the caller because a compressed object has no trustworthy plaintext size field; a zero limit is rejected before any decompression.

Container header checks happen before decryption, decompression, or CBOR decoding. A content-type, binding or key-version mismatch is reported without exposing plaintext.

### 4.4 Live state and replay

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| State from snapshot | `SnapshotPayload` | `VaultState` | Shape valid and section 6.4 invariants hold | Maps keyed by identity; root recorded; open rotation derived from pending operations | the originating types shape code, vault.replay.parent_missing, vault.replay.parent_not_folder, vault.replay.cycle, vault.replay.not_a_file, vault.replay.part_file, vault.replay.part_index, vault.replay.account_missing, vault.replay.invariant |
| Apply change record | Consumed `VaultState`, `ChangeRecordHeader` | New `VaultState` | Record shape valid; vault ID matches; revision is the next revision; base revision is the current revision | Every operation applied in order; end-of-record invariants hold; revision advances | vault.revision.base_mismatch, vault.revision.out_of_order, vault.revision.overflow, all replay errors of section 7 |
| Replay | Snapshot reference, ordered change records | `VaultState` | Records form a contiguous ascending run from the snapshot revision | Equivalent to applying each record in order; an empty run returns the snapshot state | any apply error |
| Snapshot from state | `VaultState` reference, creation `Timestamp` | `SnapshotPayload` | — | Accounts sorted by account ID, nodes by node ID, parts by file ID then part index, pending operations by operation ID; revision and key version preserved | — |
| Revision accessor | `VaultState` | `VaultRevision` | — | Current live revision | — |
| Account map | `VaultState` | Map of account ID to record | — | Immutable view | — |
| Node map | `VaultState` | Map of node ID to record | — | Immutable view | — |
| Parts for file | `VaultState`, `FileId` | Ordered part slice | — | Empty slice when the file has no parts | — |
| Storage configuration | `VaultState` | `StorageConfig` | — | Current replicated configuration | — |
| Pending operation map | `VaultState` | Map of operation ID to summary | — | Immutable view | — |
| Pending summary | `VaultState`, requesting `DeviceId` | `PendingOpsSummary` | — | Total plus per-kind counts and whether another device has a pending operation | — |
| Rotation guard | `VaultState`, requesting `DeviceId` | Success or error | — | Success only when no pending operation was started by another device | vault.pending.rotation_blocked |

Applying a record consumes the state. On error the only copy is dropped, so a partially applied state can never be observed; the caller rebuilds from the snapshot as blueprint.md 13.4 requires. `VaultState` is cloneable when a caller needs to keep a checkpoint.

### 4.5 Compaction

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| Compaction policy | Maximum records, maximum age in milliseconds, snapshots to keep | Policy value | Maximum records at least 1; maximum age at least 1; keep at least 1 | Immutable | vault.compaction.policy |
| Plan compaction | Policy, current `Timestamp`, snapshot references, change-record names, live revision | `CompactionPlan` | Snapshot and record revisions are consistent with the live revision | Deterministic trigger, target revision, optional snapshot to write, exact records to delete, exact snapshots to delete | vault.compaction.policy, vault.compaction.stale, vault.compaction.gap |
| Plan empty | Plan reference | Boolean | — | True when no snapshot is written and no object is deleted | — |
| Target revision | Plan reference | `VaultRevision` | — | Live revision supplied to the planner | — |

### 4.6 Backup mirroring

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| Plan mirror | Master object names, backup object names | `MirrorPlan` | Every name is a parsed vault object name | Copy set is master minus backup; delete set is backup minus master; duplicates collapse; both sorted ascending | — |
| Plan empty | Plan reference | Boolean | — | True when both sets are empty | — |

Disabling the backup location is the delete half of a mirror plan with an empty master set. The plan names objects only; copying, retrying and status reporting happen outside this crate (technical-spec.md 8.6).

---

## 5. Data and formats

### 5.1 Cloud object names

| Object | Pattern | Length | Revision form |
| --- | --- | --- | --- |
| Envelope | `envelope-<revision>` | 29 | 20 decimal digits, zero padded, full u64 range |
| Snapshot | `snapshot-<revision>` | 29 | 20 decimal digits, zero padded, full u64 range |
| Change record | `change-<revision>-<suffix>` | 38 | 20 decimal digits plus 8 lowercase hexadecimal suffix digits |
| Recovery copy | `<lookup-id>` | 32 | 16 bytes as lowercase hexadecimal, used by mirror plans only |

Parsing is strict: no extra characters, no uppercase hexadecimal, no signs, no whitespace, and no 19- or 21-digit revision. A 20-digit sequence that overflows u64 is rejected. The random suffix is 4 bytes drawn from the injected `Rng`; rendering is most-significant byte first, two lowercase hexadecimal digits per byte.

### 5.2 Canonical CBOR

| Rule | Detail |
| --- | --- |
| Map keys | Text keys sorted by UTF-8 byte order; this applies at every nesting level, including records, operations, provider reference maps and media metadata |
| Non-text keys | None are produced by v1 schemas; a decoder accepts them, and a hypothetical encoder sorts them by their canonical encoded bytes |
| Arrays | Order preserved exactly as supplied |
| Integers | Smallest-width CBOR integer encoding |
| Byte strings | Definite length |
| Text strings | Definite length, UTF-8 |
| Optional fields | Serialized as CBOR null unless the type omits the key when absent; the inline thumbnail key is omitted when absent |
| Unknown fields | Accepted on decode for forward compatibility; ignored by serde |
| Trailing bytes | Rejected |
| Indefinite lengths | Accepted on decode, never emitted |
| Depth | At most 64 nested arrays, maps and tags |
| Item count | At most 1,000,000 CBOR items in one payload |

Top-level snapshot map keys, in canonical order: `accounts`, `created_at`, `format_version`, `nodes`, `parts`, `pending_ops`, `revision`, `storage_config`, `vault_id`, `vault_key_version`.

Top-level change-record map keys, in canonical order: `base_revision`, `created_at`, `device_id`, `operations`, `revision`, `vault_id`.

Each `VaultOp` is a map whose `op` field carries the PascalCase variant name and whose remaining fields are the variant payload; all keys of that map are sorted with the same rule. Nested records use the field set of specs/unifs-types.md 5, sorted alphabetically rather than declaration order.

### 5.3 Snapshot payload

The payload fields and their order before sorting are exactly `SnapshotPayload` of specs/unifs-types.md 5.10: vault ID, format version, revision, vault key version, creation time, accounts, nodes, parts, storage configuration and pending operations. No field is added or removed by this crate.

### 5.4 Change-record payload

The payload fields are exactly `ChangeRecordHeader` of specs/unifs-types.md 5.11: vault ID, revision, base revision, device ID, creation time and a non-empty ordered operation list. Operation order is significant and is never reordered, merged or normalized.

### 5.5 Container parameters

| Content | Container type | Key | Binding ID | Binding number | Header key version |
| --- | --- | --- | --- | --- | --- |
| Snapshot | 2 | Vault Key | Vault ID | Snapshot revision | Payload vault key version |
| Change record | 3 | Vault Key | Vault ID | Record revision | Caller-supplied current key version |

Segment size comes from the encode options. The nonce prefix is drawn inside the container constructor from the injected `Rng`. Compression happens before sealing at the configured zstd level. Decompression happens after authentication with the caller's maximum plaintext size.

### 5.6 Live state contents

| Field | Representation | Invariant |
| --- | --- | --- |
| vault ID | Value | Equals the snapshot and every record |
| format version | Value | Equals the snapshot value; only upward patches are accepted |
| revision | Value | Snapshot revision plus the number of applied records |
| vault key version | Value | Preserved from the snapshot; rotation writes a new snapshot outside this crate |
| accounts | Map by account ID | Exactly one master; every record shape-valid |
| nodes | Map by node ID | Exactly one root; every parent exists and is a folder; no cycles; every node reaches the root |
| parts | Map by file ID to ordered part list | Only files own parts; indices are 0 through length minus 1; every account referenced exists |
| storage configuration | Value | Shape-valid |
| pending operations | Map by operation ID | Unique IDs; summaries shape-valid |
| root node | Value | Immutable for the life of a state; never moved, replaced or deleted |
| open rotation | Boolean plus scope | Derived at snapshot load from a pending VaultKeyRotation; kept consistent with rotation markers at the end of every record |

### 5.7 Compaction plan contents

| Field | Meaning |
| --- | --- |
| Target revision | The live revision the new snapshot represents |
| Snapshot to write | Present when no snapshot with the target revision is already listed; absent when a concurrent device already wrote it |
| Change records to delete | Every supplied record with revision at or below the target, sorted by revision then suffix |
| Snapshots to delete | Every supplied snapshot outside the newest kept revisions, sorted by revision; the target is never deleted |

### 5.8 Mirror plan contents

| Field | Meaning |
| --- | --- |
| Copy | Master objects absent from the backup, sorted by object kind then name |
| Delete | Backup objects absent from the master, sorted by object kind then name |

---

## 6. Behavior

### 6.1 Encode order

1. Validate the payload shape.
2. Check the object name revision against the payload revision.
3. Serialize to a CBOR value tree and sort every map.
4. Write canonical CBOR.
5. Compress at the configured zstd level.
6. Build the container header with the content type, key version, segment size, vault ID binding and revision binding.
7. Seal the container.
8. Return the complete stored object.

Any failure before sealing returns a typed error and no output.

### 6.2 Decode order

1. Reject a zero decode limit.
2. Decode the 57-byte container header through `unifs-crypto`; reject truncation, magic, version, content type and segment-size problems.
3. Compare content type, binding vault ID, binding revision and header key version with the caller's expectation.
4. Authenticate and decrypt the container.
5. Decompress with the caller's maximum plaintext size.
6. Structurally scan the CBOR: well-formedness, depth at most 64, at most 1,000,000 items, exactly one top-level item, no trailing bytes.
7. Decode into the payload type, accepting any map order and unknown fields.
8. Compare the payload vault ID and revision with the object name and expectation; for snapshots also compare the payload key version with the header.
9. Validate the payload shape.
10. Return the payload.

No step logs, formats or echoes key bytes, compressed bytes, plaintext bytes or untrusted text.

### 6.3 Revision rules

| Situation | Result |
| --- | --- |
| Record vault ID differs from the state | vault.integrity.vault_id |
| Record revision equals current revision plus one and base equals current | Applied |
| Record revision is at or below current, or more than one ahead | vault.revision.out_of_order, Conflict |
| Record base differs from current | vault.revision.base_mismatch, Conflict |
| Current revision is the maximum u64 | vault.revision.overflow, Integrity |
| Record revision at or below its base | Rejected by record shape validation |

Two records claiming the same revision are a synchronization concern. The log winner is applied by `unifs-sync`; the loser is rebased and retried. This crate accepts only the contiguous winner stream and never chooses between competitors.

### 6.4 Snapshot invariants checked on load

- The types-level snapshot shape passes: unique account, node and pending IDs; exactly one master; exactly one root folder.
- Every node parent exists and has folder kind; following parents from any node reaches the root; no cycle exists.
- Every part references an existing file node; the part's file ID equals its map key; part indices are contiguous from zero without duplicates; every part account exists.
- The root node is a folder with no parent.
- No pending operation ID is duplicated.
- An open rotation exists exactly when a pending operation of kind VaultKeyRotation is present.

A snapshot that fails any invariant is rejected before replay. The crate never repairs untrusted state silently.

### 6.5 Operation replay semantics

| Operation | Preconditions | Effect | Errors |
| --- | --- | --- | --- |
| AccountAdded | ID absent; record shape valid | Insert full record | vault.replay.account_exists, the originating types shape code |
| AccountUpdated | ID present; patch non-empty | Apply each present patch field; a present optional capacity replaces or clears the value; provider references replace the map | vault.replay.account_missing, the originating types shape code |
| AccountRemoved | ID present; no part references it | Remove the account | vault.replay.account_missing, vault.replay.account_in_use |
| NodeCreated | ID absent; parent present, existing and a folder | Insert node and parent link | vault.replay.node_exists, vault.replay.parent_missing, vault.replay.parent_not_folder, vault.replay.root |
| NodeUpdated | ID present; patch non-empty | Apply patch fields; touched node validated at end of record | vault.replay.node_missing, the originating types shape code |
| NodeMoved | ID present; not root; new parent exists, is a folder, is not the node and is not a descendant | Replace parent link | vault.replay.node_missing, vault.replay.parent_missing, vault.replay.parent_not_folder, vault.replay.root, vault.replay.cycle |
| NodeDeleted | ID present; not root; a folder has no children | Remove node; remove its parts when it is a file | vault.replay.node_missing, vault.replay.root, vault.replay.folder_not_empty |
| PartsSet | File exists and has file kind; every part file ID matches; indices equal positions; accounts exist; each part shape valid | Replace the whole part list for the file | vault.replay.not_a_file, vault.replay.node_missing, vault.replay.part_file, vault.replay.part_index, vault.replay.account_missing, the originating types shape code |
| ThumbnailSet | Node exists; bytes at most 8192 or explicit clear | Set or clear the thumbnail; touched node validated at end of record | vault.replay.node_missing, the originating types shape code |
| ConfigChanged | Patch non-empty; format version not below current | Apply configuration patch; no re-encryption is implied | vault.replay.format_downgrade, the originating types shape code |
| PendingOpSet | Summary shape valid | Insert or replace by operation ID | the originating types shape code |
| PendingOpCleared | ID present | Remove the summary | vault.replay.pending_missing |
| RotationStarted | No open rotation | Open the scope | vault.replay.rotation_open |
| RotationFinished | An open rotation exists | Close it | vault.replay.rotation_not_open |

End-of-record checks: every touched account and node passes shape validation, exactly one master remains, the root still exists and is a folder, and open rotation agrees with the pending set. If a record opens a rotation, a VaultKeyRotation pending operation must be present by the end of that record; if no rotation is open, no VaultKeyRotation pending operation may remain. This keeps a compaction snapshot sufficient to resume the rotation on a new device.

Operations within one record are applied in order. A record may therefore create a folder and then a child, remove one master and add another, or set a pending summary before starting the rotation. A failure at any point discards the consumed state.

### 6.6 Compaction trigger

Compaction is planned when any of the following holds:

- No snapshot is listed and the live revision is above zero.
- The number of distinct change-record revisions above the newest listed snapshot is at least the policy maximum.
- At least one change-record revision is above the newest listed snapshot and the newest snapshot's age is at least the policy maximum.

The age is the saturating difference between the supplied current time and the newest snapshot creation time; a snapshot creation time in the future has age zero.

### 6.7 Compaction planning

1. Validate the policy.
2. Select the newest snapshot by revision; for equal revisions use the later creation time.
3. Reject a live revision below the newest snapshot revision.
4. Build the set of distinct record revisions above the newest snapshot revision and require the set to be exactly the consecutive integers from base plus one through the live revision. Duplicates are allowed; holes and revisions above the live revision are rejected.
5. Evaluate the trigger. When not triggered, return an empty plan at the live revision, except that a snapshot already present at the live revision makes the plan a clean-up: no snapshot is written, but folded records and excess snapshots are still listed.
6. Target the live revision. The snapshot to write is absent when a snapshot with that name is already listed.
7. Delete every supplied change record with revision at or below the target.
8. Keep the newest policy number of snapshots, counting the target whether it is already listed or will be written; delete the rest.
9. Sort deletions deterministically.

Execution order is fixed by the plan's meaning: write and verify the new snapshot first, then delete folded change records, then delete old snapshots. The plan itself performs nothing.

Two devices compacting the same live revision produce the same target name and the same deletion sets. The device that writes second sees the target snapshot listed and skips the write; deleting records already deleted is harmless. Logical snapshots produced from equal states are equal even though container nonces differ.

### 6.8 Pending summary and rotation guard

The summary reports the total pending operations, one count for each kind, and whether any operation was started by a device other than the requester. The rotation guard fails with Conflict when such an operation exists, matching technical-spec.md 11.4: a rotation starts only when the vault's pending operations show nothing from other devices. A pending operation started by the requester does not block that requester.

### 6.9 Mirror planning

The master is the source of truth. Every master object absent from the backup is copied; every backup object absent from the master is deleted. Object identity is kind plus exact name; content equality is assumed for equal names, as technical-spec.md 8.6 mirrors the same objects. Duplicate input names collapse. A failed mirror is retried by the caller and never blocks the master commit. Disabling the backup is the delete set of an empty master.

### 6.10 Concurrency and crash points

- Value types are immutable; live state advances only through consuming apply calls; there is no interior mutability.
- This crate has no journal and no persisted partial state. A crash leaves the previous snapshot and the append-only log untouched; replay starts again from the last valid snapshot, as blueprint.md 13.4 requires.
- Every decoder is total over arbitrary bytes: it returns a value or a typed error, never a panic.
- `Rng` access requires exclusive borrow for the duration of a call. No clock is read.

---

## 7. Errors

### 7.1 Error type

One `thiserror` value type, `vault::Error`, carries a stable code string and one of the nine kinds of technical-spec.md 4.3. `code()` returns the stable string, `stable_kind()` returns the kind, and `ErrorKindOf` is implemented. Errors carry no key material, plaintext, compressed bytes, thumbnails, virtual names or untrusted text; identifiers may appear only as validated values when needed for diagnosis.

Errors originating in `unifs-crypto` pass through with their original code and kind. Errors originating in `unifs-types` shape validation pass through with their original `types.validate.*` code and kind, so a caller sees the precise field rule.

### 7.2 Catalog

| Code | Kind | Situation |
| --- | --- | --- |
| vault.name.unknown | Integrity | Text matches no vault object form |
| vault.name.revision | Integrity | Revision is not exactly 20 decimal digits or overflows u64 |
| vault.name.suffix | Integrity | Change suffix is not exactly 8 lowercase hexadecimal digits |
| vault.rng.entropy_unavailable | Bug | Injected RNG failed while generating a name or container nonce prefix |
| vault.integrity.content_type | Integrity | Container content type is not the expected snapshot or change record |
| vault.integrity.key_version | Integrity | Container key version differs from the expected version |
| vault.integrity.vault_id | Integrity | Payload vault ID differs from the expected vault |
| vault.integrity.revision | Integrity | Payload revision differs from the object name or header binding |
| vault.integrity.cbor | Integrity | CBOR serialization or deserialization failed |
| vault.integrity.cbor_structure | Integrity | CBOR is not well formed |
| vault.integrity.cbor_depth | Integrity | CBOR nesting exceeds 64 levels |
| vault.integrity.cbor_limit | Integrity | CBOR contains more than 1,000,000 items |
| vault.integrity.trailing | Integrity | Bytes follow the single top-level CBOR item |
| vault.encode.revision | Bug | Caller supplied an object name whose revision differs from the payload |
| vault.decode.limit | Bug | Decode limit is zero |
| vault.revision.base_mismatch | Conflict | Record base revision differs from the live revision |
| vault.revision.out_of_order | Conflict | Record revision is not exactly the next revision |
| vault.revision.overflow | Integrity | The live revision cannot advance beyond u64 maximum |
| vault.replay.account_exists | Integrity | AccountAdded uses an existing account ID |
| vault.replay.account_missing | Integrity | Update or removal names an absent account |
| vault.replay.account_in_use | Integrity | Account removal would leave parts referencing it |
| vault.replay.node_exists | Integrity | NodeCreated uses an existing node ID |
| vault.replay.node_missing | Integrity | Node operation names an absent node |
| vault.replay.parent_missing | Integrity | Parent node does not exist |
| vault.replay.parent_not_folder | Integrity | Parent exists but is a file |
| vault.replay.root | Integrity | Root would be created, moved or deleted |
| vault.replay.cycle | Integrity | Move would create a parent cycle |
| vault.replay.folder_not_empty | Integrity | Folder deletion still has children |
| vault.replay.not_a_file | Integrity | PartsSet targets a folder |
| vault.replay.part_file | Integrity | Part file ID differs from the set's file ID |
| vault.replay.part_index | Integrity | Part indices are not contiguous or contain duplicates |
| vault.replay.format_downgrade | Integrity | Config patch lowers the format version |
| vault.replay.pending_missing | Integrity | PendingOpCleared names an absent operation |
| vault.replay.rotation_open | Integrity | RotationStarted while a rotation is open |
| vault.replay.rotation_not_open | Integrity | RotationFinished without an open rotation |
| vault.replay.rotation_pending | Integrity | Open rotation and pending rotation summary disagree at record end |
| vault.replay.invariant | Integrity | End-of-record master, root or rotation invariant fails |
| vault.compaction.policy | Bug | Compaction policy has a zero maximum or zero retention |
| vault.compaction.stale | Integrity | Live revision is below the newest snapshot revision |
| vault.compaction.gap | Conflict | Record revisions are not the contiguous run above the snapshot |
| vault.pending.rotation_blocked | Conflict | Another device has a pending operation, so rotation may not start |

Every crypto container, compression and binding failure keeps its crypto code and kind. Every types shape failure keeps its types code and kind.

### 7.3 Bus boundary

This crate does not assemble the three-field bus envelope. `unifs-protocol` maps code and kind. Context passed upward contains only identifiers, revisions and numeric bounds; never raw object bytes or provider text.

---

## 8. Configuration

| Concern | Owner | Detail |
| --- | --- | --- |
| Container segment size | `unifs-types` `StorageConfig`, passed in encode options | Default 1 MiB; format bound 1 to 16,777,216 bytes |
| zstd level | `unifs-support` `AppConfig` `compression.zstd_level`, passed in encode options | Default 3; accepted 1 to 22 |
| Compaction maximum records, maximum age, snapshots to keep | `AppConfig` accessors, passed into the policy | Defaults 100 records, 7 days, 3 snapshots |
| Decode maximum plaintext | Caller (sync or db), from expected size or a configured cap | Always supplied; never unbounded |
| Current time | Injected `Clock` value at the call site | Compaction and snapshot creation only |
| Randomness | Injected `Rng` | Change suffix, container nonce prefix |

Format constants are not configuration: the 20-digit revision width, 8-digit suffix, 32-hex recovery-copy name, 64-level CBOR depth cap, 1,000,000-item CBOR cap, key-version non-zero rule and container geometry live in the format.

---

## 9. Security and privacy

| Rule | Detail |
| --- | --- |
| Keys | `SecretKey` values are borrowed from `unifs-crypto`; this crate never formats, copies or logs key bytes |
| Plaintext | Compressed or uncompressed payload bytes are never included in an error, Display or Debug output |
| Vault secrets | The payload types contain no password, key, recovery key or token by construction (specs/unifs-types.md 9) |
| Untrusted cloud bytes | Header checked before decryption; authentication before decompression; decompression bounded; CBOR structurally scanned before deserialization; no panicking path |
| Object substitution | Content type, binding ID, binding revision and key version all checked against the caller's expectation; the authenticated header also covers them |
| Compression bombs | Caller maximum enforced by `unifs-crypto`; a zero limit is refused before allocation |
| CBOR bombs | Depth and item caps reject adversarial nesting and item counts before serde recursion |
| Error content | Codes and kinds only; identifiers are validated values; no thumbnails, virtual names or display identifiers |
| Logging | The crate has no logging dependency, so vault bytes and keys cannot reach a log line from here |
| Rollback | Revisions are authenticated in the container binding; detection of an old valid snapshot is a sync concern (technical-spec.md 15) |

---

## 10. External crates

| Crate | Role | Source |
| --- | --- | --- |
| serde | Serialization derives already present on the payload types | technical-spec.md 3.3 |
| ciborium | Canonical CBOR value tree, encode and decode | technical-spec.md 3.3 |
| thiserror | `vault::Error` | technical-spec.md 3.3 |
| uuid | Pending-operation map keys and operation-ID comparison | technical-spec.md 3.3 |
| unifs-types | Payload, record and operation types | technical-spec.md 3.1 |
| unifs-support | `Rng`, error-kind trait | technical-spec.md 3.1 |
| unifs-crypto | Container, compression, secret key type | technical-spec.md 3.1 |
| proptest | Dev-dependency for replay, compaction and totality properties | technical-spec.md 3.3 |

No `zstd` dependency is declared here: compression is reached through `unifs-crypto`. No `hex` dependency is declared: object-name hexadecimal is a fixed four-byte render. Any further dependency requires the AGENTS.md approval path.

---

## 11. Test plan

Ordered micro-features for TDD. Each starts with a failing test verified to fail for the intended reason, then ends green and runs fmt, clippy, nextest, the dependency-rule script and deny.

| # | Name | Spec section | Layer | Key cases |
| --- | --- | --- | --- | --- |
| 1 | object_names | 4.1, 5.1, 6.1 | unit, known-answer, property | Envelope, snapshot and change names round-trip; 20-digit width at zero and u64 maximum; 8-digit suffix; deterministic suffix from a fixed RNG; reject 19 and 21 digits, uppercase, non-digits, overflow, wrong prefix, short and long suffix, whitespace; ordering; kind dispatch; recovery-copy name |
| 2 | error_catalog | 7, 9 | unit | Every code literal and kind; Display equals code; crypto pass-through keeps code and kind; types pass-through keeps code and kind; no secret or payload bytes in Display or Debug |
| 3 | canonical_payload_cbor | 4.2, 5.2, 5.3, 5.4 | known-answer, unit | Snapshot and change-record logical golden hex; nested maps sorted; provider reference map sorted; arrays preserve order; decode accepts shuffled map order; unknown field accepted; trailing bytes rejected; omitted thumbnail absent vs null fields |
| 4 | cbor_structure_limits | 4.2, 6.2, 9 | unit, property | Truncated items, reserved additional information, break outside a container, indefinite strings, arrays and maps, duplicate top-level item, depth 65 rejected, item cap exceeded, arbitrary bytes never panic |
| 5 | snapshot_container | 4.3, 5.5, 6.1, 6.2 | known-answer, unit | Round trip; full stored-object golden; exact name-revision binding; payload vault ID and revision checks; key-version check; wrong key; content type; wrong vault; truncated header and tag; flipped header and ciphertext bytes; decompression limit; zero limit |
| 6 | change_record_container | 4.3, 5.4, 5.5, 6.2 | known-answer, unit | Round trip; full stored-object golden; revision and base checks; key-version mismatch; wrong vault; wrong name; tampered bytes; decompression bound |
| 7 | state_from_snapshot | 4.4, 5.6, 6.4 | unit | Maps built; root recorded; canonical snapshot output ordering; duplicate account, node and pending; missing parent; parent is a file; cycle; part on folder; part file mismatch; non-contiguous indices; missing account; open rotation derived from pending |
| 8 | account_operations | 4.4, 6.5 | unit | Add, update and remove; duplicate add; missing update and remove; optional capacity set and clear; provider references replace; master transition inside one record; removing an account with parts rejected |
| 9 | node_operations | 4.4, 6.5 | unit | Create child; duplicate; missing parent; file parent; root create; update patch and touched validation at record end; move; self move; cycle; root move; delete file removes parts; delete folder with children rejected; root delete; thumbnail set and clear |
| 10 | parts_config_pending_rotation | 4.4, 6.5 | unit | PartsSet replacement; empty part list; file-identity and index rules; account reference; config patch; format downgrade; pending set replace and clear; clear missing; rotation open, double start, finish, finish without start; rotation pending consistency |
| 11 | revisions_and_replay | 4.4, 6.3, 9 | unit | Next revision accepted; gap ahead rejected; same and older revision rejected; base mismatch; vault mismatch; overflow; replay empty; replay contiguous; replay preserves order; failed apply returns no state |
| 12 | compaction_planning | 4.5, 5.7, 6.6, 6.7 | unit, property | Trigger by count at the boundary; trigger by age with one record; no trigger with zero records; no snapshot triggers; stale live revision; gap; duplicate record revisions; keep snapshots boundary; target already present skips write; deterministic duplicate compaction; deletion order; empty plan |
| 13 | pending_summary_and_guard | 4.4, 6.8 | unit | Per-kind counts; total; other-device flag; own-device pending does not block; other-device pending blocks; empty state allows rotation |
| 14 | mirror_planning | 4.6, 5.8, 6.9 | unit, property | Copy and delete difference; equal sets empty; duplicate names collapse; mixed kinds; recovery copy names; disable backup; deterministic ordering; idempotence |
| 15 | replay_equivalence_and_totality | 4.4, 6.4, 6.5, 9 | property, security | Replay over a snapshot equals sequential apply; compaction at an intermediate revision then replay of the remainder equals full replay; re-encode and decode of the live snapshot is stable; two snapshots from equal states decode equal; arbitrary byte strings never panic the decoders |

Coverage: 100% line coverage on object names, revision rules and operation replay decisions; at least 95% line coverage on the encode and decode paths; at least 85% line coverage for the crate overall (technical-spec.md 14).

---

## 12. Fixtures

| Asset | Location | Purpose |
| --- | --- | --- |
| names.txt | crates/unifs-vault/tests/fixtures/ | Valid and invalid name rows with expected revision and suffix |
| error_catalog.txt | crates/unifs-vault/tests/fixtures/ | One code and kind per row of section 7.2 |
| snapshot_payload.cbor.hex | crates/unifs-vault/tests/fixtures/ | Canonical logical CBOR for the fixed snapshot fixture |
| change_record_payload.cbor.hex | crates/unifs-vault/tests/fixtures/ | Canonical logical CBOR for the fixed change-record fixture |
| snapshot_container.hex | crates/unifs-vault/tests/fixtures/ | Complete stored snapshot container for a fixed test key, fixed nonce source, segment size and zstd level |
| change_record_container.hex | crates/unifs-vault/tests/fixtures/ | Complete stored change-record container under the same fixed inputs |
| README | crates/unifs-vault/tests/fixtures/ | Describes the fixed inputs, canonical map ordering and the test-only key |

Goldens are regenerated only by an explicit format change accepted in this spec. A mismatch is a test failure, never an automatic update. The fixture key and nonce source are test-only fixed values and are named as such.

---

## 13. Done criteria

- Every operation in section 4 is implemented and reachable from the crate root or documented public modules.
- The spec was authored before the first line of crate code.
- All 15 micro-features in section 11 were written red first and now pass; no test was weakened, skipped or deleted.
- `cargo fmt --all`, `cargo clippy -p unifs-vault --all-targets -- -D warnings`, `cargo nextest run -p unifs-vault --all-targets`, `bash scripts/check-dependency-rules.sh` and `cargo deny check` pass.
- No comments, rustdoc or spec citations exist in code, fixtures or scripts; no `unsafe`; no `unwrap`, `expect` or `panic` outside tests.
- No provider, SQLite, filesystem, OS clock or OS CSPRNG access appears in the crate; time and randomness are parameters.
- No dependency outside section 10.
- Binary layouts, name forms, CBOR ordering and golden bytes match this spec without a silent divergence.
- Replay over a snapshot reproduces the live state, and duplicate compaction is deterministic and harmless.

---

## 14. Decision log

| Topic | Decision | Source |
| --- | --- | --- |
| Crate scope | Names, codec, replay, compaction plans, pending summary, mirror plans | technical-spec.md 3.1, 8 |
| Workspace dependencies | `unifs-types`, `unifs-support`, `unifs-crypto` only | technical-spec.md 3.1 |
| External dependencies | serde, ciborium, thiserror, proptest dev-only | technical-spec.md 3.3 |
| Object name form | Structural names with 20-digit revisions and 8 lowercase hex suffix | technical-spec.md 8.1 |
| Name strictness | Lowercase only, exact width, full u64 range, no whitespace or signs | refined here for deterministic matching |
| Recovery-copy names | Represented for mirror plans only; content is out of scope | technical-spec.md 8.6 |
| Canonical CBOR | Every map key sorted by UTF-8 byte order; arrays preserve order | specs/unifs-types.md 5.1 |
| Canonicalization method | Serialize to a CBOR value tree, sort recursively, then write | refined here to remove HashMap order |
| Encode path | Canonical CBOR, then zstd, then the crypto container | technical-spec.md 8.2, 7.5 |
| Decode strictness | Unknown fields accepted for forward compatibility; trailing bytes and excessive depth or item count rejected | technical-spec.md 8.2; refined here |
| Fuzz targets | Snapshot and change-record container decoding fuzzing live in the repo `fuzz` crate through `cargo-fuzz`; the `libfuzzer-sys` runtime is the tool dependency approved under the testing row | technical-spec.md 3.3, 14 |
| CBOR safety caps | Depth 64 and 1,000,000 items | refined here for untrusted input |
| Container binding | Vault ID plus revision, content type and key version all checked | technical-spec.md 7.5 |
| Decode limit | Caller-supplied maximum plaintext; no crate default | specs/unifs-crypto.md 8 |
| Live state | Maps keyed by identity, explicit root, open rotation derived from pending operations | refined here for deterministic replay |
| Snapshot invariants | Parent, cycle, part and account references checked in addition to types shape | technical-spec.md 9.2; specs/unifs-types.md 6.2 |
| Apply atomicity | Consume the state so a failed record cannot leave a partial state observable | refined here |
| Replay strictness | No silent repair; missing or contradictory references fail | blueprint.md 13.4 |
| Account removal | Rejected while parts reference the account | technical-spec.md 12.2 |
| Format downgrade guard | Compared generically; inert while format version 1 is the only accepted value | refined here |
| Node deletion | Folder must be empty; file parts removed with the node | refined here for explicit logs |
| Pending clear | Clearing an absent operation is an error | refined here for log consistency |
| Rotation markers | Start and finish paired; open rotation requires a VaultKeyRotation pending operation at record end | technical-spec.md 11.4 |
| Rotation guard | Any pending operation from another device blocks a start | technical-spec.md 11.4, 16 item 12 |
| Compaction trigger | `>=` maximum records, `>=` maximum age with at least one record, or no snapshot | technical-spec.md 8.4 |
| Compaction target | Live revision; skip the write when the target snapshot already exists | technical-spec.md 8.4 |
| Compaction retention | Keep the newest configured count, counting the target; never delete the target | technical-spec.md 8.4 |
| Compaction gap | Conflict, because sync can supply the missing record | refined here |
| Compaction clean-up | A target snapshot already at the live revision skips the write but still lists folded records and excess snapshots | refined here |
| Duplicate compaction | Same target and deletion sets; second writer skips the write | technical-spec.md 8.4 |
| Mirror semantics | Set difference on kind plus exact name; master is truth | technical-spec.md 8.6 |
| Backup disable | Delete half of a mirror against an empty master | technical-spec.md 8.6 |
| Error model | Stable codes and kinds; crypto and types errors pass through | technical-spec.md 4.3 |
| Time and randomness | Injected parameters only; no clock or CSPRNG access | technical-spec.md 4.1 |
| Test organization | 15 ordered unit, property, known-answer and security micro-features | section 11 |
| Coverage floor | 100% on decisions, 95% on codec, 85% overall | technical-spec.md 14 |

# vault

## Purpose

`vault` defines the stored form of a vault and the in-memory state replayed from it. It encodes and decodes snapshot payloads and change record payloads, wraps them in the encrypted container from `crypto`, parses vault object names, replays change records into `VaultState`, and plans compaction and mirror work.

It does not implement encryption, compression or container framing; those come from `crypto`. It does not own keys, resolve key versions, talk to a provider, persist rows, or decide which of two change records at the same revision wins. Callers supply the Vault Key, the key version, the bytes and the object names.

```mermaid
flowchart LR
    K["Vault Key and key version"] --> V["vault"]
    B["bytes and object names"] --> V
    C["crypto: encryption, compression, framing"] --> V
    V --> E["snapshot and change-record codecs"]
    V --> N["object name parsing"]
    V --> R["replay into VaultState"]
    V --> P["compaction and mirror planning"]
```

## Position in the workspace

Workspace dependencies:

- [`crypto`](crypto.md) — container header, container encryption and decryption, zstd compression, `SecretKey`.
- [`types`](types.md) — `SnapshotPayload`, `ChangeRecordHeader`, `VaultOp`, identifiers, revisions, `ValidateShape`.
- [`support`](support.md) — the `Rng` port used for nonces and change-record suffixes, and `ErrorKindOf`.

External dependencies are `serde`, `ciborium`, `thiserror` and `uuid`. There is no filesystem, network, clock or configuration access. Time, randomness and bytes are arguments.

Crates that depend on `vault`:

- [`app`](app.md) uses the codec in commit, compaction, vault creation, rotation, recovery and rebuild flows, and keeps `VaultState` in its session state.
- [`sync`](sync.md) uses `VaultState` for rebase and rotation decisions, and `ChangeRecordName` and `EnvelopeObjectName` for revision selection and envelope lookup.

Both depend on the crate because it is the single definition of what a vault revision contains and how its objects are named and encoded. In `scripts/check-dependency-rules.sh` it is an engine crate: it must not depend on [`provider-gdrive`](provider-gdrive.md) or [`provider-local`](provider-local.md). No crate may depend on [`testkit`](testkit.md) outside dev-dependencies.

```mermaid
flowchart LR
    APP["app"] -->|"codec in commit, compaction, creation,<br/>rotation, recovery, rebuild"| V["vault"]
    APP -->|"keeps VaultState in session state"| V
    SYNC["sync"] -->|"VaultState for rebase and rotation"| V
    SYNC -->|"ChangeRecordName and EnvelopeObjectName"| V
```

## Main types and traits

| Name | Rustdoc link | Role |
| --- | --- | --- |
| `EncodeOptions` | [struct.EncodeOptions.html](../api/vault/struct.EncodeOptions.html) | Segment size, zstd level and inline-thumbnail budget for one encode call. |
| `DecodeLimits` | [struct.DecodeLimits.html](../api/vault/struct.DecodeLimits.html) | Maximum decompressed plaintext a decode call accepts. |
| `INLINE_THUMBNAIL_BUDGET_BYTES` | [constant.INLINE_THUMBNAIL_BUDGET_BYTES.html](../api/vault/constant.INLINE_THUMBNAIL_BUDGET_BYTES.html) | Default inline-thumbnail budget: 32 MiB, a quarter of the default decode limit. |
| `snapshot_inline_thumbnail_bytes`, `change_record_inline_thumbnail_bytes` | [fn.snapshot_inline_thumbnail_bytes.html](../api/vault/fn.snapshot_inline_thumbnail_bytes.html), [fn.change_record_inline_thumbnail_bytes.html](../api/vault/fn.change_record_inline_thumbnail_bytes.html) | Inline-thumbnail byte totals of a snapshot or a change record. |
| `encode_snapshot`, `decode_snapshot` | [fn.encode_snapshot.html](../api/vault/fn.encode_snapshot.html), [fn.decode_snapshot.html](../api/vault/fn.decode_snapshot.html) | Snapshot payload through the stored container. |
| `encode_change_record`, `decode_change_record` | [fn.encode_change_record.html](../api/vault/fn.encode_change_record.html), [fn.decode_change_record.html](../api/vault/fn.decode_change_record.html) | Change record payload through the stored container. |
| `encode_snapshot_payload`, `decode_snapshot_payload` | [fn.encode_snapshot_payload.html](../api/vault/fn.encode_snapshot_payload.html), [fn.decode_snapshot_payload.html](../api/vault/fn.decode_snapshot_payload.html) | Logical canonical-CBOR snapshot payload without compression or encryption. |
| `encode_change_record_payload`, `decode_change_record_payload` | [fn.encode_change_record_payload.html](../api/vault/fn.encode_change_record_payload.html), [fn.decode_change_record_payload.html](../api/vault/fn.decode_change_record_payload.html) | Logical canonical-CBOR change record payload. |
| `VaultState` | [struct.VaultState.html](../api/vault/struct.VaultState.html) | Indexed vault state: accounts, nodes, parts, config and pending operations. |
| `replay` | [fn.replay.html](../api/vault/fn.replay.html) | Builds a state from a snapshot and applies change records in order. |
| `PendingOpsSummary` | [struct.PendingOpsSummary.html](../api/vault/struct.PendingOpsSummary.html) | Counts of in-flight vault operations by kind for one device. |
| `SnapshotObjectName` | [struct.SnapshotObjectName.html](../api/vault/struct.SnapshotObjectName.html) | `snapshot-<20 digits>` object name. |
| `ChangeRecordName` | [struct.ChangeRecordName.html](../api/vault/struct.ChangeRecordName.html) | `change-<20 digits>-<8 hex>` object name with a 4-byte suffix. |
| `EnvelopeObjectName` | [struct.EnvelopeObjectName.html](../api/vault/struct.EnvelopeObjectName.html) | `envelope-<20 digits>` object name. |
| `VaultObjectName`, `VaultObjectKind` | [enum.VaultObjectName.html](../api/vault/enum.VaultObjectName.html), [enum.VaultObjectKind.html](../api/vault/enum.VaultObjectKind.html) | Any vault object name, or its kind. |
| `CompactionPolicy` | [struct.CompactionPolicy.html](../api/vault/struct.CompactionPolicy.html) | Record count, age and snapshot retention thresholds. |
| `SnapshotRef` | [struct.SnapshotRef.html](../api/vault/struct.SnapshotRef.html) | A snapshot name plus its creation time, as input to planning. |
| `plan_compaction`, `CompactionPlan` | [fn.plan_compaction.html](../api/vault/fn.plan_compaction.html), [struct.CompactionPlan.html](../api/vault/struct.CompactionPlan.html) | Pure planner for the next snapshot and the objects to delete. |
| `plan_mirror`, `MirrorPlan` | [fn.plan_mirror.html](../api/vault/fn.plan_mirror.html), [struct.MirrorPlan.html](../api/vault/struct.MirrorPlan.html) | Pure set difference between a Master and a Backup object list. |
| `Error` | [struct.Error.html](../api/vault/struct.Error.html) | Crate error with a stable code and an `ErrorKind`. |

```mermaid
flowchart TD
    subgraph CODEC["Codec"]
        EO["EncodeOptions / DecodeLimits"]
        EF["encode and decode<br/>payload and stored object"]
    end
    subgraph STATE["State"]
        VS["VaultState"]
        RP["replay"]
        PS["PendingOpsSummary"]
    end
    NAMES["object names<br/>Snapshot, ChangeRecord, Envelope"]
    subgraph PLAN["Planning"]
        CP["CompactionPolicy / SnapshotRef"]
        PC["plan_compaction"]
        PM["plan_mirror"]
    end
    ERR["Error: code plus ErrorKind"]
    EO --> EF
    VS --> RP
    NAMES --> RP
    CP --> PC
    PC --> ERR
    PM --> ERR
```

## How it works

### Payload codec

The payload functions are the inner layer. They validate the record, serialize it to canonical CBOR and deserialize it with the same rules.

```mermaid
flowchart LR
    A["payload value"] --> B["validate_shape"]
    B --> C["encode_canonical<br/>sort every map by key bytes"]
    C --> D["CBOR bytes"]
    D --> E["scan<br/>depth cap and item budget"]
    E --> F["deserialize"]
    F --> G["validate_shape"]
    G --> H["payload value"]
```

1. `encode_snapshot_payload` calls `SnapshotPayload::validate_shape`, then `cbor::encode_canonical`.
2. `encode_change_record_payload` calls `ChangeRecordHeader::validate_shape`, then `cbor::encode_canonical`.
3. Decoding runs the structural scan, deserializes, then validates shape.

Canonical encoding serializes the value to a `ciborium::Value`, recursively sorts every map by key bytes, and writes the result. Text keys sort by their UTF-8 bytes; other keys sort by their encoded bytes. Array order is preserved, which keeps change-record operation order stable.

### Stored object codec

Both object kinds use the same pipeline:

```text
payload -> canonical CBOR -> zstd -> container header + AEAD -> object bytes
```

Encoding a snapshot in `crates/vault/src/stored.rs::encode_snapshot`:

1. Reject a name whose revision differs from `snapshot.revision` with `vault.encode.revision`.
2. Copy the payload and apply the inline-thumbnail budget (below).
3. Encode the payload.
4. Compress it with the supplied zstd level.
5. Build a `ContainerHeader` with content type `Snapshot`, the payload's `vault_key_version`, the segment size, a binding id made from the vault id bytes, the binding number set to the revision, and a fresh nonce prefix from the injected `Rng`.
6. Encrypt with the supplied `SecretKey`, which is the Vault Key for that key version.

Encoding a change record is the same, except the caller supplies the key version and the binding number comes from `record.revision`. The suffix in the object name is not part of the binding.

### Inline-thumbnail budget

An inline thumbnail is capped at 8,192 bytes per node, but a vault can hold thousands of nodes, so the sum can outgrow the caller's decode limit and make the vault's own snapshot undecodable. Encoding therefore keeps inline thumbnails only while their cumulative total stays within `EncodeOptions::inline_thumbnail_budget`, which defaults to `INLINE_THUMBNAIL_BUDGET_BYTES` (32 MiB, a quarter of the default 128 MiB decode limit).

1. Snapshot nodes are visited in `NodeId` order, independent of their order in the payload. Change-record operations are visited in operation order.
2. A thumbnail is kept while the running total plus its length is at most the budget. The first one that does not fit ends the prefix: every later thumbnail is omitted, so the kept set is deterministic.
3. An omitted snapshot node thumbnail becomes `None`. An omitted `NodeRecordPatch` thumbnail also becomes `None`, which means "no thumbnail change", not "clear".
4. An omitted `ThumbnailSet` operation is removed, and an omitted `NodeUpdated` whose patch held only the thumbnail is removed, because neither has a neutral form. Other operations are never removed. If that would empty the operation list, the first omitted operation is kept so the record stays valid.
5. A warning with kept and omitted counts and byte totals goes to stderr. Encoding never fails because of the budget; only thumbnail fields are lost.

The budget is an encode-side policy only. Decoding never applies it: an older object whose thumbnails exceed the budget still decodes while it fits the decode limit.

Decoding checks layers in this order:

1. A zero `DecodeLimits` is a caller bug: `vault.decode.limit`.
2. Decode the 57-byte container header.
3. Require the expected content type: `vault.integrity.content_type`.
4. Verify binding against the expected vault id and the revision in the object name: `crypto.integrity.binding` on failure.
5. For a change record, require the header key version to equal the argument before decryption: `vault.integrity.key_version`.
6. Decrypt: `crypto.integrity.aead` on a wrong key or tampered ciphertext.
7. Decompress within the caller limit: `crypto.integrity.compression_bound`.
8. Decode and validate the payload.
9. Cross-check the payload: vault id (`vault.integrity.vault_id`), revision against the name (`vault.integrity.revision`), and for a snapshot the payload key version against the header (`vault.integrity.key_version`).

### Building state from a snapshot

`VaultState::from_snapshot` validates the snapshot shape first, then builds the indexes.

```mermaid
flowchart TD
    S["SnapshotPayload"] --> V["validate_shape"]
    V --> I["insert accounts and nodes"]
    I --> R["find the single root"]
    R --> P["check every parent exists and is a folder"]
    P --> C["walk parent chains, reject cycles"]
    C --> T["group parts by file: file and account exist, indices 0..n"]
    T --> O["derive open rotation from pending ops"]
    O --> F["VaultState"]
```

1. Insert accounts by `AccountId`, nodes by `NodeId` and parts into a per-file group.
2. Find the single root node with no parent. A missing root is `vault.replay.invariant`.
3. Require every parent to exist and to be a folder: `vault.replay.parent_missing`, `vault.replay.parent_not_folder`.
4. Walk every parent chain to reject cycles: `vault.replay.cycle`.
5. For every part, require the file to exist and to be a file (`vault.replay.not_a_file`) and the account to exist (`vault.replay.account_missing`). Sort each file's parts by index and require indices `0..n` with no gaps (`vault.replay.part_index`).
6. Index pending operations by operation id. An open rotation is derived from a pending operation of kind `VaultKeyRotation`; there is no separate field.

### Replaying change records

`VaultState::apply_change_record` consumes the state and returns the next state. `replay` folds it over a record slice.

1. Validate the record shape. Shape errors appear before any revision error.
2. Require the same vault id: `vault.integrity.vault_id`.
3. Require `revision == current + 1`: `vault.revision.out_of_order`, or `vault.revision.overflow` at `u64::MAX`.
4. Require `base_revision == current`: `vault.revision.base_mismatch`.
5. Apply each `VaultOp` in order.
6. Set the state revision and run the end-of-record checks.

Operation rules:

| Operation | Rules |
| --- | --- |
| `AccountAdded` | The account id must be new (`vault.replay.account_exists`). |
| `AccountUpdated` | The account must exist (`vault.replay.account_missing`); set fields from the patch. |
| `AccountRemoved` | The account must exist and no part may reference it (`vault.replay.account_in_use`). |
| `NodeCreated` | The id must be new; a root creation is rejected (`vault.replay.root`); the parent must exist and be a folder. |
| `NodeUpdated` | The node must exist; `encryption_mode` and `key_version` are fixed at creation and a patch that changes them is rejected (`vault.replay.node_identity`); set the other fields from the patch. |
| `NodeMoved` | The node must exist, must not be the root, and the new parent must exist, be a folder, and not be the node or one of its descendants. |
| `NodeDeleted` | The node must exist, must not be the root, and a folder must be empty. Deleting a file also removes its parts. |
| `ThumbnailSet` | The node must exist. |
| `PartsSet` | The target must be a file; every part must carry that file id, have contiguous indices from zero, and reference a known account; an empty list clears the parts. |
| `ConfigChanged` | A format version may stay the same or rise, never fall (`vault.replay.format_downgrade`); encryption default and segment size are set from the patch. |
| `PendingOpSet` | Insert or replace the summary by operation id. |
| `PendingOpCleared` | The operation must exist (`vault.replay.pending_missing`). |
| `RotationStarted` | No rotation may already be open (`vault.replay.rotation_open`). |
| `RotationFinished` | The scope must match the open rotation (`vault.replay.rotation_not_open`). |

End-of-record checks in `crates/vault/src/state/apply.rs::finish_record`:

1. Every touched account and node that still exists must validate.
2. Exactly one account must have role `Master`, otherwise `vault.replay.invariant`.
3. The root must still be a folder with no parent.
4. The rotation state derived from pending operations must equal the open rotation, otherwise `vault.replay.rotation_pending`.

The diagram shows replay building a `VaultState` from a snapshot and change records in revision order, and how `plan_compaction` uses the live revision, snapshot refs and record names to produce a `CompactionPlan`.

```mermaid
flowchart LR
    subgraph replay
        S["SnapshotPayload"] --> F["VaultState::from_snapshot"]
        F --> V["VaultState"]
        R["ChangeRecordHeader in revision order"] --> A["VaultState::apply_change_record"]
        V --> A
        A --> V
    end
    V -->|live revision| Q["plan_compaction"]
    P["SnapshotRef list"] --> Q
    N["ChangeRecordName list"] --> Q
    Q --> C["CompactionPlan"]
    C --> TR["target_revision"]
    C --> W["snapshot_to_write"]
    C --> D["change_records_to_delete"]
    C --> E["snapshots_to_delete"]
```

### Compaction planning

`plan_compaction` is pure. Inputs are the policy, `now`, snapshot refs, change record names and the live revision. It returns a plan or a `vault.compaction.*` error.

```mermaid
flowchart TD
    A["policy, now, snapshots, records, live revision"] --> B["latest snapshot by revision then created_at"]
    B --> C{"live revision below base?"}
    C -->|yes| E1["vault.compaction.stale"]
    C -->|no| D{"record above live or a gap?"}
    D -->|yes| E2["vault.compaction.gap"]
    D -->|no| T{"any trigger?"}
    T -->|no| N["empty plan"]
    T -->|yes| P["snapshot at the live revision unless one exists there"]
    P --> R["delete supplied records at or below live"]
    R --> K["keep the newest keep_snapshots, delete the rest"]
```

1. Choose the latest snapshot by `(revision, created_at)`. With no snapshot, the base revision is `0`.
2. Reject `live_revision < base` with `vault.compaction.stale`.
3. Reject any record above the live revision, or a non-contiguous set of records from `base + 1` through `live`, with `vault.compaction.gap`.
4. Trigger compaction when any of these holds: no snapshot exists and the live revision is above zero; the number of active records is at least `max_records`; the latest snapshot is at least `max_age_ms` old and at least one active record exists; or a snapshot already exists at the live revision and records are present, which only cleans up.
5. Plan a snapshot at the live revision unless one already exists there.
6. Delete every supplied record name at or below the live revision, deduplicated and sorted.
7. Keep the newest `keep_snapshots` snapshots counting the planned target, and delete the rest in ascending name order.

### Mirror planning

`plan_mirror` converts both object lists to sets. `copy` is Master minus Backup; `delete` is Backup minus Master. Both outputs are sorted by `VaultObjectName`, which orders by kind first and then by revision, suffix or lookup id. The function is infallible and inspects names only, never object content.

```mermaid
flowchart LR
    M["Master names"] --> SM["set"]
    B["Backup names"] --> SB["set"]
    SM --> C["copy = Master minus Backup"]
    SB --> C
    SM --> D["delete = Backup minus Master"]
    SB --> D
    C --> S["sorted by VaultObjectName"]
    D --> S
```

## Key design decisions

- **Two codec layers.** The logical payload and the encrypted container are separate functions. Tests and tools can inspect or produce canonical CBOR without keys, while production objects always go through `crypto`.
- **The thumbnail budget constrains writes, not reads.** Encoding keeps the inline-thumbnail total under a quarter of the default decode limit, in deterministic order, and drops only thumbnails with a warning. Decoding stays untouched so existing objects over the budget remain readable.
- **Canonical CBOR on write, tolerant CBOR on read.** Encoding sorts map keys at every level, so equal payloads produce equal bytes. Decoding accepts any map order and unknown top-level fields.
- **A structural scan before serde.** `crates/vault/src/cbor.rs` walks the input with a depth cap and an item budget before deserialization. The limits are enforced before serde sees the bytes.
- **Strict succession, not gap repair.** A change record must extend the current revision by exactly one and name the current revision as its base. The crate reports a conflict; it does not search for the missing record.
- **Whole-record invariants.** Master uniqueness, the root shape and rotation agreement are checked after all operations in a record. A single record can therefore move the Master role between accounts or start a rotation and add its pending summary in one atomic step.
- **Open rotation is derived, not stored.** `open_rotation` comes from a pending `VaultKeyRotation` summary on load and from `RotationStarted` during replay. One representation cannot drift from the other.
- **Names are sortable identities.** Revisions are zero-padded to 20 digits, so lexicographic order equals numeric order. The random 4-byte change suffix allows several record names at one revision.
- **The header binds before it decrypts.** Content type, vault id and revision are checked before AEAD, so a correctly encrypted object from another vault or revision fails with `crypto.integrity.binding` instead of being accepted and later misapplied.
- **Planning is separate from execution.** Compaction and mirror functions take plain inputs and return names to write or delete. They perform no I/O, which makes their decisions deterministic and testable.
- **Stable codes plus semantic kinds.** Every failure carries a stable code and an `ErrorKind`. Codes produced by the crate are listed in `Error::catalog`; conversion from `crypto` and `types` preserves their code and kind, so callers see one taxonomy.

```mermaid
flowchart LR
    D1["two codec layers"] --> P1["inspect CBOR without keys"]
    D2["canonical write, tolerant read"] --> P2["equal payloads give equal bytes"]
    D4["strict succession"] --> P4["conflict reported, not repaired"]
    D5["whole-record invariants"] --> P5["one record can move Master<br/>or start a rotation atomically"]
    D6["header binds before decrypt"] --> P6["foreign object fails as binding"]
    D7["planning separate from execution"] --> P7["deterministic and testable"]
```

## Errors

`vault::Error` is the only error type. `Display` prints the stable code. `Debug` prints the code and kind only, not payload bytes. Accessors are `code` and `stable_kind`. `Error::catalog()` returns the full `(code, kind)` list, and `crates/vault/tests/error_catalog.rs` compares it to `crates/vault/tests/fixtures/error_catalog.txt`.

| Code family | Examples | Kind | Cause |
| --- | --- | --- | --- |
| `vault.name.*` | `vault.name.unknown`, `vault.name.revision`, `vault.name.suffix` | `Integrity` | The object name prefix, the 20 revision digits or the 8 suffix digits are wrong. |
| `vault.rng.entropy_unavailable` | — | `Bug` | The injected `Rng` failed while generating a change-record suffix. |
| `vault.integrity.*` | `content_type`, `key_version`, `vault_id`, `revision`, `cbor`, `cbor_structure`, `cbor_depth`, `cbor_limit`, `trailing` | `Integrity` | A container field, a payload field or the CBOR structure disagrees with the expected object. |
| `vault.encode.revision` | — | `Bug` | The caller paired a name with a payload of a different revision. |
| `vault.decode.limit` | — | `Bug` | The caller passed a zero `DecodeLimits`. |
| `vault.revision.*` | `base_mismatch`, `out_of_order`, `overflow` | `Conflict`, `Conflict`, `Integrity` | A record does not extend the current state exactly. |
| `vault.replay.*` | `account_*`, `node_*`, `parent_*`, `root`, `cycle`, `folder_not_empty`, `not_a_file`, `part_*`, `format_downgrade`, `pending_missing`, `rotation_*`, `invariant` | `Integrity` | The record or snapshot violates a state rule. |
| `vault.compaction.*` | `policy`, `stale`, `gap` | `Bug`, `Integrity`, `Conflict` | The policy has a zero limit, or the inputs contradict the live revision. |
| `vault.pending.rotation_blocked` | — | `Conflict` | Another device has a pending vault operation. |

Errors from dependencies pass through unchanged: `From<crypto::Error>` and `From<types::Error>` keep the original code and kind. Callers therefore also see `crypto.integrity.aead`, `crypto.integrity.binding`, `crypto.integrity.compression_bound`, `crypto.integrity.truncated`, `crypto.integrity.segment_size` and `types.validate.*`.

How callers handle them:

- `Conflict` means the local view is out of date. Reload the snapshot or rebase before retrying.
- `Integrity` means the object or record is corrupt or mismatched. It is not retried.
- `Bug` means the caller passed an invalid combination, such as a mismatched name or a zero limit.

```mermaid
flowchart TD
    E["vault::Error"] --> N["vault.name.*<br/>Integrity"]
    E --> R["vault.revision.*<br/>Conflict / Integrity"]
    E --> RP["vault.replay.*<br/>Integrity"]
    E --> I["vault.integrity.*<br/>Integrity"]
    E --> C["vault.compaction.*<br/>Bug / Integrity / Conflict"]
    E --> B["encode.revision, decode.limit,<br/>rng.entropy_unavailable<br/>Bug"]
    E --> PD["pending.rotation_blocked<br/>Conflict"]
    E --> DEP["crypto.* and types.validate.*<br/>passed through unchanged"]
```

`app` wraps the error as `AppError::Vault`; `sync` converts it and preserves code and kind. See [error-model](../concepts/error-model.md).

## Configuration and features

The crate has no Cargo features and reads no configuration. Every tunable is an argument:

| Parameter | Type | Where | Valid values | Workspace config key |
| --- | --- | --- | --- | --- |
| Segment size | `u32` | `EncodeOptions::segment_size` | `1..=16_777_216`, enforced by `crypto` | `container.segment_size`, default `1048576` |
| zstd level | `i32` | `EncodeOptions::zstd_level` | `1..=22`, enforced by `crypto` | `compression.zstd_level`, default `3` |
| Decode limit | `usize` | `DecodeLimits::max_plaintext_bytes` | Non-zero | `vault.decode_limit_bytes`, default `134217728` |
| Inline-thumbnail budget | `usize` | `EncodeOptions::inline_thumbnail_budget` | Any | none, fixed default `33554432` |
| Max records | `u32` | `CompactionPolicy::max_records` | Non-zero | `compaction.max_records`, default `100` |
| Max age | `u64` | `CompactionPolicy::max_age_ms` | Non-zero | `compaction.max_age`, default `604800000` |
| Keep snapshots | `u32` | `CompactionPolicy::keep_snapshots` | Non-zero | `compaction.keep_snapshots`, default `3` |

```mermaid
flowchart LR
    CFG["support::AppConfig"] --> APP["app: commit.rs and compaction.rs"]
    APP --> EO["EncodeOptions<br/>segment size, zstd level"]
    APP --> DL["DecodeLimits<br/>max plaintext bytes"]
    APP --> CP["CompactionPolicy<br/>max records, max age, keep snapshots"]
    EO --> ENC["vault encode"]
    DL --> ENC
    DL --> DEC["vault decode"]
    CP --> PC["plan_compaction"]
```

`app` builds these values from `support::AppConfig` in `crates/app/src/commit.rs` and `crates/app/src/compaction.rs`. The vault crate itself never loads them. See [configuration](../concepts/configuration.md).

Fixed format constants, not tunables:

- Object names use 20 decimal revision digits, a 4-byte change suffix rendered as 8 lowercase hex digits, and 32 lowercase hex digits for a recovery copy.
- The CBOR scan rejects nesting deeper than 64 and more than 1,000,000 scanned items.
- Snapshot and change-record containers are always built with the object layout defined by `crypto`.
- The inline-thumbnail budget is 32 MiB by default. At the 8,192-byte per-thumbnail cap that is 4,096 thumbnails, while the 128 MiB decode limit holds 16,384.

## Testing

Unit tests cover private helpers: `crates/vault/src/cbor/tests.rs` tests key sorting and indefinite strings; `crates/vault/src/state/tests.rs` tests the format-version rule.

Integration tests in `crates/vault/tests/`:

- `canonical_payload_cbor.rs` — payload goldens, round trips, operation order, key sorting, unknown fields, trailing bytes.
- `snapshot_container.rs` and `change_record_container.rs` — container goldens, round trips, wrong key, wrong key version, wrong vault or revision, content-type confusion, header and ciphertext tampering, truncation, decompression bounds, RNG failure.
- `thumbnail_budget.rs` — under-budget round trips, over-budget encode stays within the budget, deterministic omission under node reordering, a legacy over-budget object still decodes, change-record clear operations survive, and the state reports its thumbnail total.
- `cbor_structure_limits.rs` — reserved CBOR headers, truncation, depth and item limits, arbitrary bytes.
- `object_names.rs` — fixture round trips, invalid names, ordering, RNG failure, property round trips.
- `state_from_snapshot.rs`, `revisions_and_replay.rs`, `account_operations.rs`, `node_operations.rs`, `parts_config_pending_rotation.rs`, `pending_summary_and_guard.rs` — every operation rule, revision rule, account and node invariant, pending summary and rotation guard.
- `replay_equivalence_and_totality.rs` — compaction at every split point preserves the live state; property tests over random operation scripts and arbitrary bytes.
- `compaction_planning.rs` and `mirror_planning.rs` — trigger boundaries, stale and gap errors, retention, determinism, property tests.
- `error_catalog.rs` — the catalog matches the fixture exactly.

Helpers live in `crates/vault/tests/support/mod.rs`: fixed ids, `base_snapshot`, `base_change_record`, record and part builders, `assert_golden`, and CBOR tree helpers. `crates/vault/tests/fixtures/mod.rs` reads `names.txt`. Randomness comes from `support::test_util::FixedSeedRng` and `FailingRng`, not from a real entropy source.

Goldens live in `crates/vault/tests/fixtures/`. `assert_golden` rewrites a fixture only when `UPDATE_GOLDEN=1` is set; a mismatch is a failure, never an automatic update.

```mermaid
flowchart TD
    T["cargo nextest run -p vault"] --> U["unit tests<br/>cbor helpers, format version"]
    T --> I["crates/vault/tests/"]
    I --> A["codec and containers<br/>canonical CBOR, snapshot, change record, limits"]
    I --> B["names and state<br/>object names, snapshot, replay, operations"]
    I --> C["planning<br/>compaction, mirror, replay equivalence"]
    I --> D["error catalog"]
    A --> FX["fixtures and support helpers<br/>assert_golden, FixedSeedRng"]
    B --> FX
    C --> FX
```

Run the crate tests:

```sh
cargo nextest run -p vault
```

## Gotchas

- `apply_change_record` consumes the state. It mutates its own value and returns it; on error that value is dropped. Clone first if the previous state must remain observable, or use `replay`, which builds a fresh state from a snapshot.
- Shape validation runs before vault and revision checks. A malformed record reports `types.validate.*`, not `vault.revision.*`.
- End-of-record checks see only the final state. An intermediate step may temporarily have two Master accounts or a missing Master account; only the record result must satisfy the invariant.
- A rotation start and its pending summary must be in the same record, and so must a rotation finish and the summary clear. Otherwise the end-of-record rotation check fails with `vault.replay.rotation_pending`.
- `RotationStarted` carries a `device_id`, but the state ignores it. `rotation_guard` looks at `started_by_device` on pending operations, not at the open rotation.
- `VaultState::Debug` prints the vault id, revision, key version, root id and collection counts. Account identifiers and node names are absent. Do not use it for diagnostics that need those values.
- `to_snapshot_payload` emits maps in key order: accounts by id, nodes by id, pending operations by id, and parts grouped by file id in part-index order. A state loaded from a differently ordered snapshot saves in this order.
- The thumbnail budget lives in the container encode functions only. `encode_snapshot_payload` and `encode_change_record_payload` encode whatever they are given, which is how a legacy over-budget object is produced in tests.
- An omitted thumbnail is not a clear. A dropped `ThumbnailSet` leaves the previous thumbnail in place, while a `ThumbnailSet` with `None` still clears it.
- The budget warning is written to stderr because `vault` has no logging dependency.
- Canonical CBOR sorts map keys by raw UTF-8 bytes, not by RFC 7049 length-first ordering. Payload keys are text, so internal round trips are stable, but the bytes are not interchangeable with another canonical-CBOR implementation.
- The decoder accepts unknown top-level fields and any map order. It rejects trailing bytes, nesting above 64 and more than 1,000,000 scanned items.
- A zero `DecodeLimits` fails before the header is read, so even an empty input reports `vault.decode.limit`.
- Name parsing accepts only lowercase hex in a change suffix and in a recovery copy. `LookupId::parse_hex` would accept uppercase, but `VaultObjectName::parse` rejects it first.
- A 32-character lowercase hex string is parsed as a recovery copy even when it is all digits. It never falls through to `vault.name.unknown`.
- Snapshot and change-record encoding both reject a name revision that differs from the payload revision with a `Bug` error. The caller is expected to build both from the same revision.
- The crate never looks up a key by version. `decode_change_record` checks the header key version against the argument before decryption, but the caller must already hold the Vault Key for that version. A wrong key still fails as `crypto.integrity.aead`.
- Compaction treats records at or below the base snapshot as stale but still deletes them when a plan is produced. Only records above the base count toward the trigger.
- Compaction retention orders snapshots by revision name only. `created_at` selects the latest snapshot as the base, but it does not affect which snapshots are kept.
- `plan_mirror` compares names only. Two objects with the same name but different bytes produce an empty plan.
- `now` and `SnapshotRef::created_at` are the only time inputs to compaction. A snapshot created in the future has age zero and cannot trigger the age rule.

```mermaid
flowchart LR
    G1["apply_change_record consumes state"] --> G1R["clone first or use replay"]
    G2["shape validation runs first"] --> G2R["types.validate.* not vault.revision.*"]
    G3["checks see only the final state"] --> G3R["intermediate states may violate"]
    G4["rotation start and summary<br/>must share a record"] --> G4R["else vault.replay.rotation_pending"]
    G5["plan_mirror compares names only"] --> G5R["same name, different bytes: empty plan"]
```

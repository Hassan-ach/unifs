# types

## Purpose

`types` defines the shared vocabulary of the workspace: identifiers, domain records, vault operations, error kinds, timestamps, hashes and text helpers (NFC normalization and case folding). It has no I/O, no clock, no configuration loading and no cryptography; callers supply bytes, time and decisions. Persisted shapes live here so that every crate reads and writes the same fields.

```mermaid
flowchart LR
    C["callers"] -->|"bytes, time, decisions"| T["types"]
    T --> ID["typed identifiers"]
    T --> REC["persisted records and patches"]
    T --> E["error kind and detail"]
    T --> H["timestamps, hashes, text helpers"]
    T -.->|"not here"| N["I/O, clock, config, crypto"]
```

## Position in the workspace

- Depends on no workspace crate. External dependencies: `serde`, `thiserror`, `time`, `uuid`, `unicode-normalization`.
- Every workspace crate except [`daemon`](daemon.md) has `types` in its dependency list, including [`ui-nsh`](ui-nsh.md) and [`ui-cli`](ui-cli.md); `daemon` reaches it through [`app`](app.md), and [`provider-gdrive`](provider-gdrive.md) uses it only as a dev-dependency.
- The crate is listed in the `ENGINE` set in `scripts/check-dependency-rules.sh`; it must not depend on [`provider-gdrive`](provider-gdrive.md) or [`provider-local`](provider-local.md).
- It exists so that `protocol`, [`vault`](vault.md), [`db`](db.md), [`storage`](storage.md), [`sync`](sync.md) and the providers exchange one definition of a record instead of importing each other.

```mermaid
flowchart LR
    D["daemon"] --> A["app"] --> T["types"]
    T -.->|"ENGINE rule: must not depend on"| P["provider-gdrive / provider-local"]
```

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    types --> USERS["workspace dependents: app, credstore, crypto, db, ipc, media, oauth-kit, protocol, provider-api, provider-local, storage, support, sync, testkit, ui-cli, ui-nsh, vault, vfs"]

```

## Main types and traits

| Name | Rustdoc link | Role |
| --- | --- | --- |
| `VaultId` | [struct.VaultId.html](../api/types/struct.VaultId.html) | UUID identity of one vault. |
| `AccountId` | [struct.AccountId.html](../api/types/struct.AccountId.html) | UUID identity of one storage account. |
| `NodeId` | [struct.NodeId.html](../api/types/struct.NodeId.html) | UUID identity of a file or folder in the vault tree. |
| `FileId` | [type.FileId.html](../api/types/type.FileId.html) | Alias of `NodeId`; part records point at the file they belong to. |
| `DeviceId` | [struct.DeviceId.html](../api/types/struct.DeviceId.html) | UUID of the device that authored a change. |
| `RequestId` | [struct.RequestId.html](../api/types/struct.RequestId.html) | UUID used to correlate an operation or transaction. |
| `LookupId` | [struct.LookupId.html](../api/types/struct.LookupId.html) | 16-byte identifier used to look up a recovery key copy. |
| `BindingId` | [struct.BindingId.html](../api/types/struct.BindingId.html) | 16-byte identifier that binds an encrypted container to a file. |
| `CloudObjectName` | [struct.CloudObjectName.html](../api/types/struct.CloudObjectName.html) | 16-byte name of an encrypted cloud object. |
| `ProviderObjectId` | [struct.ProviderObjectId.html](../api/types/struct.ProviderObjectId.html) | Provider-native object id as a string, at most 256 bytes. |
| `VaultRevision`, `EnvelopeRevision` | [VaultRevision](../api/types/struct.VaultRevision.html), [EnvelopeRevision](../api/types/struct.EnvelopeRevision.html) | Monotonic counters with `Ord`. |
| `VaultFormatVersion` | [struct.VaultFormatVersion.html](../api/types/struct.VaultFormatVersion.html) | Persisted format version; only value `1` validates. |
| `KeyVersion` | [struct.KeyVersion.html](../api/types/struct.KeyVersion.html) | Key generation number; `0` is invalid. |
| `PartIndex` | [struct.PartIndex.html](../api/types/struct.PartIndex.html) | Zero-based index of a part inside a file. |
| `Timestamp` | [struct.Timestamp.html](../api/types/struct.Timestamp.html) | Validated unix milliseconds, `0` through year 3000. |
| `ProviderTimestamp` | [struct.ProviderTimestamp.html](../api/types/struct.ProviderTimestamp.html) | Raw provider timestamp string plus an optional parsed unix millisecond value. |
| `AppHash` | [struct.AppHash.html](../api/types/struct.AppHash.html) | 32-byte hash computed by the app. |
| `ProviderHash` | [struct.ProviderHash.html](../api/types/struct.ProviderHash.html) | Provider checksum; currently MD5 with a 16-byte digest. |
| `ErrorKind` | [enum.ErrorKind.html](../api/types/enum.ErrorKind.html) | Stable error category used for handling and retry decisions. |
| `ErrorDetail` | [enum.ErrorDetail.html](../api/types/enum.ErrorDetail.html) | Machine-readable sub-reason inside an `Error`. |
| `Error` | [struct.Error.html](../api/types/struct.Error.html) | Error value with a stable code, kind, detail and optional field name. |
| `ValidateShape` | [trait.ValidateShape.html](../api/types/trait.ValidateShape.html) | Explicit shape validation for persisted records. |
| `AccountRecord`, `AccountRecordPatch` | [AccountRecord](../api/types/struct.AccountRecord.html), [AccountRecordPatch](../api/types/struct.AccountRecordPatch.html) | Stored account row and its optional-field update form. |
| `NodeRecord`, `NodeRecordPatch` | [NodeRecord](../api/types/struct.NodeRecord.html), [NodeRecordPatch](../api/types/struct.NodeRecordPatch.html) | Stored file or folder row and its optional-field update form. |
| `MediaMetadata` | [struct.MediaMetadata.html](../api/types/struct.MediaMetadata.html) | Optional width, height and duration for media nodes. |
| `PartRecord` | [struct.PartRecord.html](../api/types/struct.PartRecord.html) | One stored part of a file, including its provider location and hashes. |
| `PendingVaultOpSummary` | [struct.PendingVaultOpSummary.html](../api/types/struct.PendingVaultOpSummary.html) | Summary of an in-flight vault-wide operation. |
| `SnapshotPayload` | [struct.SnapshotPayload.html](../api/types/struct.SnapshotPayload.html) | Complete vault state: config, accounts, nodes, parts and pending operations. |
| `ChangeRecordHeader` | [struct.ChangeRecordHeader.html](../api/types/struct.ChangeRecordHeader.html) | One change record with its base revision, revision and operation list. |
| `VaultOp` | [enum.VaultOp.html](../api/types/enum.VaultOp.html) | Single mutation applied to a vault snapshot. |
| `StorageConfig`, `StorageConfigPatch` | [StorageConfig](../api/types/struct.StorageConfig.html), [StorageConfigPatch](../api/types/struct.StorageConfigPatch.html) | Persisted vault storage configuration and its update form. |
| `ProviderId` | [enum.ProviderId.html](../api/types/enum.ProviderId.html) | Provider name on the wire: `gdrive` or `local`. |
| `AccountRole`, `AccountStatus` | [AccountRole](../api/types/enum.AccountRole.html), [AccountStatus](../api/types/enum.AccountStatus.html) | Account role and connection state. |
| `NodeKind`, `NodeStatus`, `PartStatus` | [NodeKind](../api/types/enum.NodeKind.html), [NodeStatus](../api/types/enum.NodeStatus.html), [PartStatus](../api/types/enum.PartStatus.html) | Node and part lifecycle states. |
| `EncryptionMode` | [enum.EncryptionMode.html](../api/types/enum.EncryptionMode.html) | Whether a file is stored encrypted or plain. |
| `ProviderChecksumAlg`, `PendingVaultOpKind`, `RotationScope` | [ProviderChecksumAlg](../api/types/enum.ProviderChecksumAlg.html), [PendingVaultOpKind](../api/types/enum.PendingVaultOpKind.html), [RotationScope](../api/types/enum.RotationScope.html) | Checksum algorithm, pending operation kind and rotation scope. |
| `normalize_nfc` | [fn.normalize_nfc.html](../api/types/fn.normalize_nfc.html) | NFC normalization for text that is about to be validated or compared. |
| `casefold`, `casefold_nfc` | [fn.casefold.html](../api/types/fn.casefold.html), [fn.casefold_nfc.html](../api/types/fn.casefold_nfc.html) | Lowercases with the `ß`/`ẞ` and `ς`/`Σ` special cases; `casefold_nfc` also normalizes the result to NFC. |
| `DEFAULT_SEGMENT_SIZE_BYTES`, `THUMBNAIL_MAX_BYTES` | [DEFAULT_SEGMENT_SIZE_BYTES](../api/types/constant.DEFAULT_SEGMENT_SIZE_BYTES.html), [THUMBNAIL_MAX_BYTES](../api/types/constant.THUMBNAIL_MAX_BYTES.html) | Default container segment size and the thumbnail byte cap. |

```mermaid
classDiagram
    class SnapshotPayload {
        +accounts
        +nodes
        +parts
        +storage_config
        +pending_ops
    }
    class AccountRecord
    class NodeRecord
    class PartRecord
    class MediaMetadata
    class StorageConfig
    class VaultOp
    SnapshotPayload *-- AccountRecord
    SnapshotPayload *-- NodeRecord
    SnapshotPayload *-- PartRecord
    SnapshotPayload *-- StorageConfig
    NodeRecord *-- MediaMetadata
    PartRecord --> NodeRecord : file_id
    VaultOp ..> SnapshotPayload : applies to
```

## How it works

### Identifier parsing

UUID identifiers (`VaultId`, `AccountId`, `NodeId`, `DeviceId`, `RequestId`) parse through `parse_str` or `FromStr`:

1. A string whose length is not 36 is rejected before parsing.
2. `Uuid::parse_str` must succeed. The UUID version is not checked.
3. Failure returns `types.parse.uuid.invalid_format` with `ErrorKind::Integrity`.

16-byte identifiers (`LookupId`, `BindingId`, `CloudObjectName`) parse through `parse_hex`:

1. The input must be exactly 32 ASCII hexadecimal digits.
2. Pairs are decoded into 16 bytes. Upper- and lower-case input are both accepted.
3. `to_lower_hex` always produces lower-case output.

`ProviderObjectId` has two constructors. `new` checks the 256-byte limit only. `parse_bytes` also rejects invalid UTF-8.

### Record validation

Records are plain structs with public fields. Construction does not validate anything.

1. The caller builds the record.
2. The caller calls `ValidateShape::validate_shape`.
3. Validation returns the first failure as `types.validate.<record>.<field>`, with `ErrorKind::Integrity` and `field` set to the failing field.
4. Only then should the record be persisted or serialized.

### Patches

Patch structs use `Option<Option<T>>` for nullable fields:

- `None` leaves the field unchanged.
- `Some(value)` sets a new value.
- `Some(None)` clears an optional field.

`has_change` reports whether any field is set. `VaultOp::AccountUpdated` and `VaultOp::NodeUpdated` reject a patch with no change.

### Snapshot validation

`SnapshotPayload::validate_shape` runs these checks in order:

1. `format_version` must be `1`, `vault_key_version` must be non-zero, and `created_at` must be in range.
2. `storage_config` must validate.
3. Every account must validate, account ids must be unique, and exactly one account must have role `Master`.
4. Every node must validate, node ids must be unique, and exactly one node must have `parent_id: None`; that root must be a folder.
5. Every part must validate.
6. Pending operation ids must be unique.

The checks do not verify that a part references an existing file, that a node's parent exists, that the parent graph is acyclic, or that part offsets and indices are consistent.

### Serialization

All persisted types use serde. UUIDs and 16-byte identifiers serialize as byte strings, not text. Digests and thumbnails also serialize as byte strings. Deserializers accept either a byte string or a byte sequence and enforce decode caps:

- 16 bytes for UUID and fixed-size identifiers.
- 32 bytes for digests.
- 8192 bytes for thumbnails.

A CBOR golden test pins the encoded bytes of a snapshot; each `VaultOp` variant has a CBOR round-trip test. `VaultOp` uses an internal `op` tag with PascalCase variant names, such as `NodeCreated`; its field names stay snake_case.

The diagram shows a record's path from construction through validation and CBOR encoding, and back from decoding to caller-requested validation.

```mermaid
flowchart LR
    C["build record with public fields"] --> V["ValidateShape::validate_shape"]
    V -->|ok| S["serde serialize"]
    V -->|fail| E["Error: types.validate.&lt;record&gt;.&lt;field&gt;<br/>ErrorKind::Integrity"]
    S --> B["CBOR bytes<br/>ids, digests, thumbnails as byte strings"]
    B --> D["deserialize with decode caps<br/>ids 16, digest 32, thumbnail 8192 bytes"]
    D --> R["record"]
    R -->|caller calls| V
```

### Vault operation impact

`VaultOp::affected_node_ids` and `VaultOp::affected_account_ids` scan the variant and return deduplicated ids in first-seen order. Account, config, pending and rotation operations report no node ids. `PartsSet` reports the file id and every distinct account used by its parts. Change records and their operation lists are described in [operation journals](../concepts/operation-journals.md).

## Key design decisions

- **Typed identifiers instead of raw UUIDs.** Each identity has its own type, so a `NodeId` cannot be passed where an `AccountId` is expected. Parsing and formatting stay in one place.
- **Ordering for identifiers.** UUID identifiers compare by their 16 wire bytes; fixed-size identifiers compare by their byte arrays. Sorting is stable across platforms and independent of text formatting.
- **Binary serialization.** Identifiers, digests and thumbnails use serde byte strings because persisted data is CBOR, not JSON. Text encoding would spend space and invite case differences.
- **Validation is explicit, not in constructors.** Records can be built incrementally, deserialized, and tested before validation. The same `ValidateShape` path serves fresh records and decoded snapshots.
- **Patches, not whole-record replacement.** An update names only the fields that change. The double option preserves the difference between "unchanged" and "cleared".
- **Stable error codes plus semantic kinds.** `code` is the machine-facing identity, `kind` drives handling, `detail` supports precise tests, and `field` names the failing record field.
- **NFC is required, not applied silently.** Validation rejects text that is not NFC; callers use `normalize_nfc` explicitly before saving. A stored name therefore has exactly one byte representation.
- **Provider timestamps keep both forms.** The provider's original string is preserved and a parsed unix millisecond value is optional. An unparseable provider format still round-trips.
- **Status rules encode lifecycle.** Folders are always `Complete`. Files that are `Complete` or `Flagged` must have `stored_size_bytes`. Deleting and pending states exist only on files.
- **No I/O and no ambient time.** The crate never reads a clock or a file. Callers pass `Timestamp` values and bytes.

```mermaid
flowchart LR
    subgraph risk["risk"]
        P1["id mix-ups"]
        P2["unchanged vs cleared"]
        P3["invalid persisted data"]
        P4["same name, many byte forms"]
    end
    subgraph decision["decision"]
        S1["typed identifiers"]
        S2["Option&lt;Option&lt;T&gt;&gt; patches"]
        S3["explicit ValidateShape"]
        S4["NFC required"]
    end
    P1 --> S1
    P2 --> S2
    P3 --> S3
    P4 --> S4
```

## Errors

`types::Error` is the only error type. It has four public fields:

- `code: Cow<'static, str>` — stable machine-facing code.
- `kind: ErrorKind` — one of `Transient`, `RateLimited`, `AuthExpired`, `QuotaExceeded`, `NotFound`, `Integrity`, `Conflict`, `UserActionRequired`, `Bug`.
- `detail: ErrorDetail` — the precise reason.
- `field: Option<&'static str>` — the failing field, when one exists.

`Display` prints the code only. Accessors are `error_kind()` and `error_code()`.

Code families:

| Code | Cause | Kind |
| --- | --- | --- |
| `types.parse.uuid.invalid_format` | UUID string is not 36 characters or does not parse. | `Integrity` |
| `types.parse.<id>.invalid_length` | Fixed-size hex id is not 32 characters. | `Integrity` |
| `types.parse.<id>.invalid_hex` | Fixed-size hex id contains a non-hex character. | `Integrity` |
| `types.parse.provider_object_id.too_long` | Provider object id exceeds 256 bytes. | `Integrity` |
| `types.parse.provider_object_id.invalid_utf8` | Provider object id bytes are not UTF-8. | `Integrity` |
| `types.validate.<record>.<field>` | A record or snapshot invariant failed. | `Integrity` |
| `types.internal.invalid_enum` | A wire enum string has no matching variant. | `Bug` |

The constructors are crate-private. Ordinary callers receive an error from parsing or validation; the fields are public, so a caller that needs a specific value can also build one directly. Callers inspect `kind` for handling and use `code` for stable reporting. The retry policy in [support](support.md) treats `Integrity` as a hard failure, so a corrupt payload is not retried. Handling rules are described in [error model](../concepts/error-model.md).

```mermaid
flowchart TD
    E["types::Error: code + kind + detail + field"] --> P["types.parse.*"]
    E --> V["types.validate.&lt;record&gt;.&lt;field&gt;"]
    E --> I["types.internal.invalid_enum"]
    P --> K1["ErrorKind::Integrity"]
    V --> K1
    I --> K2["ErrorKind::Bug"]
    K1 --> R["support retry policy: hard failure, not retried"]
    K2 --> R2["report as a bug"]
```

## Configuration and features

The crate has no Cargo features and reads no configuration.

Tunable constants:

| Constant | Value | Meaning |
| --- | --- | --- |
| `DEFAULT_SEGMENT_SIZE_BYTES` | `1_048_576` | Segment size written by `StorageConfig::new_vault_default`. |
| `THUMBNAIL_MAX_BYTES` | `8192` | Maximum inline thumbnail size for validation and decoding. |
| `ProviderObjectId::MAX_LEN` | `256` | Maximum provider object id length. |
| `ProviderTimestamp::MAX_ORIGINAL_LEN` | `64` | Maximum raw provider timestamp length. |

`StorageConfig` is the persisted vault configuration, not the application configuration. It holds `vault_format_version`, `encryption_default` and `container_segment_size_bytes`. Application configuration lives in `support::AppConfig`.

Persisted value bounds:

- `VaultFormatVersion` must be `1`.
- `KeyVersion` must be non-zero.
- `Timestamp` must be within `0..=32_503_680_000_000` unix milliseconds.
- `container_segment_size_bytes` must be `1..=16_777_216`.
- Account `display_identifier` must be 1–320 bytes.
- Account `provider_references` holds at most 16 entries; keys are at most 64 bytes and values at most 256 bytes.
- Node names hold 1–255 Unicode scalar values. `.` and `..` are rejected, as are `/`, `\`, NUL and control characters.
- Node `mime_type` is 1–255 bytes and required for files, forbidden for folders.
- Part `byte_length` must be non-zero.
- Pending operation `note` is at most 128 bytes.

```mermaid
flowchart LR
    C1["DEFAULT_SEGMENT_SIZE_BYTES = 1 MiB"] --> U1["StorageConfig::new_vault_default"]
    C2["THUMBNAIL_MAX_BYTES = 8192"] --> U2["thumbnail validation and decoding"]
    C3["ProviderObjectId::MAX_LEN = 256"] --> U3["ProviderObjectId::new / parse_bytes"]
    C4["ProviderTimestamp::MAX_ORIGINAL_LEN = 64"] --> U4["ProviderTimestamp"]
    B["persisted bounds: format 1, key version above 0, segment 1..=16 MiB"] --> V["ValidateShape"]
```

## Testing

- Unit tests live in `crates/types/src/unit_tests.rs` and cover parsing, ordering, validation codes, redacted `Debug`, snapshot invariants and vault operation impact.
- Property tests in `crates/types/tests/property.rs` cover UUID round-trips, hex round-trips and bad hex lengths.
- A golden test in `crates/types/tests/snapshot_golden.rs` encodes with `ciborium`, decodes, compares the value, and compares the hex bytes against `crates/types/tests/fixtures/minimal_snapshot.cbor.hex`. `crates/types/tests/vault_op_golden.rs` round-trips each `VaultOp` through CBOR without a byte fixture.
- To regenerate the snapshot fixture, run `UPDATE_GOLDEN=1 cargo nextest run -p types`. The test then writes the new hex instead of asserting.

Run the crate tests with:

```sh
cargo nextest run -p types
```

```mermaid
flowchart LR
    U["src/unit_tests.rs"] --> U1["parsing, ordering, validation codes, redacted Debug, snapshot invariants, VaultOp impact"]
    P["tests/property.rs"] --> P1["UUID and hex round-trips, bad hex lengths"]
    G["tests/snapshot_golden.rs"] --> G1["CBOR encode/decode + hex fixture"]
    O["tests/vault_op_golden.rs"] --> O1["each VaultOp CBOR round-trip"]
    F["UPDATE_GOLDEN=1"] --> G
```

## Gotchas

- `FileId` is an alias of `NodeId`, not a distinct type. A file id and a folder id are interchangeable to the compiler; only the field usage distinguishes them.
- Validation is never automatic. A `NodeRecord` built with an invalid name or a zero `KeyVersion` exists until someone calls `validate_shape`.
- `MediaMetadata` implements `ValidateShape` as a no-op. Any width, height or duration combination is accepted, including duration without dimensions.
- Patch fields are double options. `Some(None)` clears a value; `None` is not a clear.
- UUID parsing does not enforce a UUID version. Any 36-character UUID text parses.
- Hex identifiers accept upper-case input but never produce it. Comparisons are on bytes, so case never affects equality, but stored text differs if a caller writes its own hex.
- `ProviderObjectId` accepts an empty string. Only the length limit and UTF-8 are checked.
- `ProviderTimestamp` ordering compares parsed milliseconds only when both values parsed. If either is `None`, it compares the raw strings, even when the other value parsed.
- `Timestamp` rejects negative values. Code that uses `-1` as a sentinel cannot store it.
- `SnapshotPayload` requires exactly one `Master` account and exactly one root folder. An empty snapshot does not validate.
- `ChangeRecordHeader` requires `base_revision < revision` and a non-empty operation list.
- `AccountRecord`'s `Debug` prints `display_identifier:[redacted]` and only the count of `provider_references`. `NodeRecord`'s `Debug` is non-exhaustive and prints only id, parent, kind, name, status and thumbnail byte count. Do not rely on either for full diagnostics.
- `ErrorDetail::InternalEncoder` is declared but never constructed. No code path produces it.
- `Error`'s `Display` prints only the code, not the detail or field. Log the fields explicitly when diagnosing.
- Only `casefold`, `casefold_nfc` and `normalize_nfc` are exported. `is_nfc_utf8` and `require_nfc` are public inside the crate but not re-exported, so callers can normalize or fold text but cannot ask the crate whether text is already NFC.

```mermaid
flowchart LR
    A["FileId is an alias of NodeId"] --> A1["the compiler cannot tell a file id from a folder id"]
    B["constructors do not validate"] --> B1["an invalid record exists until validate_shape"]
    C["Debug redacts fields"] --> C1["do not use it for diagnostics"]
    D["ProviderTimestamp: one side unparsed"] --> D1["ordering falls back to raw strings"]
    E["Timestamp rejects negatives"] --> E1["-1 cannot be used as a sentinel"]
```

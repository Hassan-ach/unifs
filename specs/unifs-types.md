# unifs-types

Crate specification for shared identifiers, vault domain records, vault operations, and cross-cutting value types. Companion to technical-spec.md sections 3.1, 4.3, 4.4, 8.2, 8.3, 8.5, 9.1, 10.1 ordering, 11.1 ordering, and 14. Implements no blueprint section by itself; it supplies the vocabulary those sections assume.

---

## 1. Purpose and boundaries

### 1.1 What this crate does

- Defines every identifier and enumerated status used across engine crates and the replaceable UI dependency surface (technical-spec.md 3.1, 3.2).
- Defines the logical contents of vault snapshot and change-record payloads (technical-spec.md 8.2) and every vault operation variant (technical-spec.md 8.3).
- Defines the stable error kind enum and stable error code strings consumed by the message bus error envelope (technical-spec.md 4.3).
- Provides parse and shape validation for untrusted decoded data. Validation never checks graph consistency (parent exists, replay correctness, or quota).

### 1.2 What this crate must never do

- Any I/O: network, filesystem, database, credential store, clock, or randomness (technical-spec.md 3.1, 4.1).
- Cryptographic operations, key material, passwords, recovery keys, OAuth tokens, authorization codes, or opaque credential blobs (technical-spec.md 7.7, 5.2, blueprint.md 6.3).
- Local filesystem paths in vault-serialized types (upload paths belong to unifs-protocol only).
- Placement, rebase, sync, journal apply, replay, compaction, or retry policy (technical-spec.md 4.1, 8.3, 9.2).
- Bus commands, queries, events, or the core handle (unifs-protocol).
- Provider wire contracts beyond the provider identifier enum (location kinds stay in unifs-provider-api).
- Container, envelope, or compression formats (unifs-crypto, unifs-vault).

---

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What it uses from unifs-types |
| --- | --- | --- |
| Depends on | none (workspace) | — |
| Depended on by | unifs-support | ErrorKind, identity and enum types for configuration and error mapping trait |
| | unifs-protocol | IDs and enums embedded in thin DTOs |
| | unifs-provider-api | ProviderId, shared account-facing enums |
| | unifs-crypto | BindingId, VaultId, FileId, key version types |
| | unifs-vault | Snapshot payload types, VaultOp, StorageConfig |
| | unifs-db | Same records for apply projection (behavior in db spec) |
| | unifs-vfs, unifs-storage, unifs-sync, unifs-media, unifs-app | Domain nouns and VaultOp emission |
| | unifs-ui-gpui | IDs and enums only (technical-spec.md 3.2) |

### 2.2 Parent document sections

| Section | Role in this spec |
| --- | --- |
| technical-spec.md 3.1 | Crate responsibility boundary |
| technical-spec.md 4.3 | Nine error kinds; bus code field |
| technical-spec.md 4.4 | Logging and Debug redaction rules for types |
| technical-spec.md 8.2 | Snapshot and change-record field model |
| technical-spec.md 8.3 | VaultOp variant set |
| technical-spec.md 8.5 | Pending long-running operation summary |
| technical-spec.md 9.1 | Column alignment for record fields |
| technical-spec.md 10.1, 11.1 | Ordering rules for identifiers and provider times |
| technical-spec.md 17 phase 1 | Implementation order relative to foundation |

Out of scope here: sections 5 (bus shapes), 6 (provider contract), 7 (binary crypto layouts), 9.2 apply rules, 11 sync protocol details, 12 device flows.

### 2.3 Local revision

The SQLite local revision (technical-spec.md 9.1 meta) is defined in specs/unifs-db.md, not in this crate.

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| Vault | Encrypted metadata layer; logical state is a snapshot plus ordered change records (blueprint.md 6, technical-spec.md 8). |
| Vault revision | Monotonic u64 identifying a snapshot or change-record position in the vault log (technical-spec.md 8.1, 8.2). Distinct from envelope revision. |
| Envelope revision | Monotonic u64 for the password envelope object sequence (technical-spec.md 7.3, 11.3). Not interchangeable with vault revision. |
| Node | One row in the virtual tree; either a file or a folder (technical-spec.md 9.1). |
| File | A node whose kind is file. Parts always refer to a file node ID. |
| Part | A byte range of a file stored on one account (technical-spec.md 9.1, blueprint.md 6.2). |
| Master account | Holds vault objects, envelope, and recovery copies (technical-spec.md 8.1, blueprint.md 6.3). |
| Secondary account | Connected storage account that holds data parts only (technical-spec.md 6.1). |
| Backup account | Optional second account mirroring vault and recovery locations (technical-spec.md 8.6). |
| Provider identifier | Which storage backend an account uses (v1: Google Drive only). |
| Cloud object name | Opaque provider-side name for a file part; 128-bit random value encoded as 32 lowercase hex digits (blueprint.md 7.2, technical-spec.md 8.1 for contrast with structural vault names). |
| Provider object ID | Opaque string returned by the provider API for an object (technical-spec.md 6.1). |
| Lookup ID | 16-byte value naming a recovery copy object (technical-spec.md 7.2). |
| Binding ID | 16-byte file ID or vault ID bound into a container header (technical-spec.md 7.5). |
| Storage configuration | Vault-replicated policy subset (encryption default, segment size, format version), not local config.toml. |
| Vault operation | One atomic change to vault state appended to a change record (technical-spec.md 8.3). |
| Pending vault operation | Summary of a long-running structural operation visible in the vault for multi-device recovery (technical-spec.md 8.5). |

---

## 4. Public contract

Operations are pure functions and accessors unless noted. Side effects: none. Errors: types::Error mapped per section 7.

### 4.1 ErrorKind and codes

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| error_kind_of | Reference to types::Error | ErrorKind | — | Every error maps to exactly one of the nine kinds in technical-spec.md 4.3 | — |
| error_code_of | Reference to types::Error | Stable code string | — | Code is one of the catalog in section 7; never empty | — |

### 4.2 Identity parsing

Each row applies to the type named. Text form is used at UI and logging boundaries; vault CBOR uses the wire form in section 5.

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| parse_uuid_identity | UTF-8 text, 36 characters hyphenated UUID | VaultId, AccountId, NodeId, DeviceId, or RequestId | — | Wire form is 16 bytes big-endian UUID octet sequence in CBOR | types.parse.uuid.invalid_format |
| parse_lookup_id | Exactly 32 hex digits (case insensitive) | LookupId | — | Wire form is 16 bytes | types.parse.lookup_id.invalid_length, types.parse.lookup_id.invalid_hex |
| parse_binding_id | Exactly 32 hex digits | BindingId | Same as lookup id rules | 16 bytes | same pattern with binding_id |
| parse_cloud_object_name | Exactly 32 hex digits | CloudObjectName | — | Represents 128-bit part name | types.parse.cloud_object_name.* |
| parse_provider_object_id | UTF-8 string | ProviderObjectId | Length at most 256 bytes | Opaque; no character set restriction beyond UTF-8 | types.parse.provider_object_id.too_long, types.parse.provider_object_id.invalid_utf8 |

### 4.3 Ordering

| Operation | Input | Output | Preconditions | Postconditions |
| --- | --- | --- | --- | --- |
| compare_identifiers | Two values of the same ID type | Less, equal, or greater | Types that participate in tie-breaks implement total order | Order equals lexicographic order of canonical wire bytes (section 5.1) |
| compare_provider_timestamps | Two ProviderTimestamp | Less, equal, or greater | — | If both parse to UTC instants, order by instant (millisecond); else lexicographic order on original_string |

Participating ID types for tie-breaks: AccountId, NodeId, VaultId, DeviceId, VaultRevision, EnvelopeRevision, CloudObjectName, LookupId.

### 4.4 Record validation

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| validate_shape | Any record type in section 5 | Success or error | — | Checks field ranges, enum validity, hash lengths, thumbnail size, string bounds; does not check referential integrity | types.validate.* per field |

### 4.5 VaultOp metadata

| Operation | Input | Output | Preconditions | Postconditions |
| --- | --- | --- | --- | --- |
| affected_node_ids | VaultOp reference | Ordered list of NodeId (may be empty) | — | Pure function of op variant and payload; duplicates removed, order preserved by first appearance |
| affected_account_ids | VaultOp reference | Ordered list of AccountId | Same | Same |

### 4.6 Serialization

All vault-domain records and VaultOp variants support serde serialization suitable for CBOR (technical-spec.md 8.2). The crate does not expose serde in the public contract table beyond: round-trip equality tests are required per section 11. Encoding to bytes for golden tests uses ciborium in dev-dependencies only.

---

## 5. Data and formats

### 5.1 Wire encoding conventions (logical CBOR)

| Rule | Detail |
| --- | --- |
| UUID identities | CBOR byte string, length 16, octets in standard UUID order |
| u64 revisions | CBOR unsigned integer, full u64 range |
| u16 format version | CBOR unsigned integer |
| u32 counters | Part index, key version: CBOR unsigned integer |
| Fixed hashes | CBOR byte string with exact length |
| Text | CBOR text string, UTF-8, NFC normalized on validate for node and account display fields |
| Optional fields | Omitted keys deserialize as absent; absent means None |
| Map key order for goldens | Encode maps with keys sorted lexicographically by UTF-8 byte order of field names; first party to serialize defines golden bytes |
| Float | No float fields in v1 types |

### 5.2 Scalar and enum types

| Type | Wire / storage | Invariants |
| --- | --- | --- |
| VaultFormatVersion | u16 | Value 1 in first release |
| VaultRevision | u64 | validate_shape: no reserved sentinel values |
| EnvelopeRevision | u64 | Separate type from VaultRevision |
| KeyVersion | u32 | Zero disallowed for live records |
| PartIndex | u32 | Zero-based contiguous per file in a PartsSet list |
| ProviderId | Text | v1 allowed value exactly gdrive (lowercase) |
| AccountRole | Text or small int map in CBOR | master, secondary, backup |
| AccountStatus | Enum | active, disconnected |
| NodeKind | Enum | file, folder |
| NodeStatus | Enum | complete, flagged, deleting, pending (part upload in progress at metadata level), absent on folders except complete when present |
| PartStatus | Enum | pending, complete, verified, deleting |
| EncryptionMode | Enum | encrypted, plain (plain = unencrypted user content per blueprint.md 5.2) |
| ProviderChecksumAlg | Enum | md5 (v1 only) |
| PendingVaultOpKind | Enum | migration, vault_key_rotation, recovery_set_replacement, master_account_move |
| RotationScope | Enum | vault_key (carried by RotationStarted/Finished) |

### 5.3 Hash and time value types

| Type | Fields | Sizes |
| --- | --- | --- |
| ProviderHash | algorithm: ProviderChecksumAlg, digest: byte string | digest length 16 when algorithm is md5 |
| AppHash | digest | 32 bytes BLAKE3 |
| Timestamp | unix_ms: i64 | UTC, millisecond precision; validate_shape rejects timestamps before 1970-01-01 or after 3000-01-01 |
| ProviderTimestamp | original_string: string, parsed_unix_ms: optional i64 | original_string length at most 64; parsed field set when parse succeeds |

### 5.4 StorageConfig (vault-replicated)

| Field | Type | Default in new vault | validate_shape |
| --- | --- | --- | --- |
| vault_format_version | VaultFormatVersion | 1 | Must be supported version |
| encryption_default | EncryptionMode | plain unless set at vault creation | — |
| container_segment_size_bytes | u32 | 1048576 (1 MiB, technical-spec.md 4.5) | Must be positive; at most 16777216 |

### 5.5 AccountRecord

| Field | Type | Notes |
| --- | --- | --- |
| account_id | AccountId | — |
| provider | ProviderId | — |
| display_identifier | string | Non-empty, max 320 characters; non-secret PII |
| status | AccountStatus | — |
| role | AccountRole | Exactly one master per snapshot |
| total_capacity_bytes | optional u64 | Unknown quota represented as absent |
| used_capacity_bytes | optional u64 | — |
| provider_references | map string to string | Max 16 entries; keys max 64 chars; values max 256 chars; opaque provider folder IDs etc. |

### 5.6 NodeRecord

| Field | Type | Notes |
| --- | --- | --- |
| node_id | NodeId | — |
| parent_id | optional NodeId | Absent only for the root folder |
| kind | NodeKind | — |
| name | string | 1 to 255 UTF-8 scalars; must not be . or .. |
| created_at | Timestamp | — |
| modified_at | Timestamp | modified_at not before created_at |
| mime_type | optional string | Required when kind is file; absent when folder |
| size_bytes | optional u64 | Plaintext size for files |
| stored_size_bytes | optional u64 | Required when kind is file and status is complete or flagged |
| encryption_mode | EncryptionMode | Required for files |
| key_version | KeyVersion | Required for files |
| provider_hash | optional ProviderHash | Optional until upload completes |
| app_hash | optional AppHash | Optional until upload completes |
| status | NodeStatus | Folders use complete only |
| media_metadata | optional MediaMetadata | — |
| inline_thumbnail | optional byte string | Absent until set; max 8192 bytes; authoritative vault copy per technical-spec.md 16 item 6 |

### 5.7 MediaMetadata

| Field | Type | Notes |
| --- | --- | --- |
| width_pixels | optional u32 | — |
| height_pixels | optional u32 | — |
| duration_ms | optional u64 | — |

Deeper extraction rules belong to unifs-media; this crate only validates shape and bounds.

### 5.8 PartRecord

| Field | Type | Notes |
| --- | --- | --- |
| file_id | FileId | Alias of NodeId; must reference a file node in apply (db spec) |
| part_index | PartIndex | — |
| byte_offset | u64 | — |
| byte_length | u64 | Must be positive |
| account_id | AccountId | — |
| provider_object_id | ProviderObjectId | — |
| cloud_object_name | CloudObjectName | — |
| provider_hash | optional ProviderHash | — |
| app_hash | optional AppHash | — |
| provider_modified_at | ProviderTimestamp | From provider at upload (technical-spec.md 9.1) |
| status | PartStatus | — |

### 5.9 PendingVaultOpSummary

| Field | Type | Notes |
| --- | --- | --- |
| op_id | Uuid as byte string | Unique within vault |
| kind | PendingVaultOpKind | — |
| started_by_device | DeviceId | — |
| started_at | Timestamp | — |
| subject_account_id | optional AccountId | Set for migration and master move |
| note | optional string | Max 128 chars; diagnostic only, not shown as provider text |

### 5.10 Snapshot payload aggregate

Logical type SnapshotPayload used by unifs-vault encoding.

| Field | Type |
| --- | --- |
| vault_id | VaultId |
| format_version | VaultFormatVersion |
| revision | VaultRevision |
| vault_key_version | KeyVersion |
| created_at | Timestamp |
| accounts | ordered list of AccountRecord |
| nodes | ordered list of NodeRecord |
| parts | ordered list of PartRecord |
| storage_config | StorageConfig |
| pending_ops | ordered list of PendingVaultOpSummary |

validate_shape on SnapshotPayload: duplicate IDs forbidden in each list; at most one master role; root folder exists exactly one node with absent parent; thumbnail and hash rules per record.

### 5.11 Change record header aggregate

| Field | Type |
| --- | --- |
| vault_id | VaultId |
| revision | VaultRevision |
| base_revision | VaultRevision |
| device_id | DeviceId |
| created_at | Timestamp |
| operations | non-empty ordered list of VaultOp |

validate_shape: base_revision less than revision; operation list non-empty; each op validate_shape passes.

### 5.12 VaultOp variants and payloads

Each variant is one CBOR map with discriminant field op (text) and payload fields below.

**AccountAdded** — full AccountRecord.

**AccountUpdated** — account_id plus patch: any subset of display_identifier, status, role, total_capacity_bytes, used_capacity_bytes, provider_references; at least one patch field present.

**AccountRemoved** — account_id.

**NodeCreated** — full NodeRecord (inline_thumbnail typically absent).

**NodeUpdated** — node_id plus patch fields from NodeRecord except node_id and parent_id; at least one field.

**NodeMoved** — node_id, new_parent_id (optional for root violation disallowed in validate_shape: new_parent_id must be present except root cannot move).

**NodeDeleted** — node_id.

**PartsSet** — file_id, ordered list of PartRecord for that file replacing all prior parts for the file in replay semantics (db spec).

**ThumbnailSet** — node_id, inline_thumbnail byte string (max 8192) or explicit null to clear.

**ConfigChanged** — patch of StorageConfig fields; at least one field; vault_format_version patch only upward in apply (db/vault spec).

**PendingOpSet** — full PendingVaultOpSummary.

**PendingOpCleared** — op_id.

**RotationStarted** — scope RotationScope vault_key only in v1; device_id that started.

**RotationFinished** — scope; matches open rotation (db spec).

### 5.13 FileId

FileId is the same wire type as NodeId. validate_shape on PartRecord ensures file_id is syntactically valid as UUID only; kind check deferred to unifs-db.

---

## 6. Behavior

### 6.1 Ordering and determinism

- Identifier comparison for tie-breaks uses section 4.3 and technical-spec.md 10.1, 11.1.
- VaultOp list order in a change record is significant; this crate does not reorder, merge, or normalize lists.
- SnapshotPayload list order is not semantically required for replay but encoders should emit accounts sorted by AccountId, nodes sorted by NodeId, parts sorted by file_id then part_index for stable goldens.

### 6.2 Validation versus business rules

- validate_shape rejects impossible encodings only.
- Referential integrity, revision monotonicity across a stream of change records, and RotationStarted/Finished pairing are enforced in unifs-db and unifs-vault, not here.

### 6.3 Concurrency

Types are Send and Sync. No interior mutability in public types.

### 6.4 Crash points

This crate has no journaled state. No crash points.

---

## 7. Errors

### 7.1 ErrorKind enum

Members exactly: Transient, RateLimited, AuthExpired, QuotaExceeded, NotFound, Integrity, Conflict, UserActionRequired, Bug (technical-spec.md 4.3).

types::Error never uses Transient, RateLimited, AuthExpired, QuotaExceeded, Conflict, or UserActionRequired except through forward compatibility in error_code_of mapping table for future variants; current parse and validate errors map to Integrity or Bug.

### 7.2 types::Error structure

Each variant carries: stable code string, detail enum (static variants naming which validator failed, no user free text), and optional structured fields safe to log (expected length, field name token).

### 7.3 Mapping table (v1)

| Situation | ErrorKind | Code |
| --- | --- | --- |
| Invalid UUID text | Integrity | types.parse.uuid.invalid_format |
| Invalid lookup, binding, cloud hex | Integrity | types.parse.lookup_id.invalid_length (and sibling codes) |
| Provider object id too long | Integrity | types.parse.provider_object_id.too_long |
| validate_shape any record | Integrity | types.validate.<record>.<field> |
| Internal enum value out of range after deserialize | Bug | types.internal.invalid_enum |
| Encoder produced inconsistent state in tests only | Bug | types.internal.encoder |

unifs-support defines a trait implemented for types::Error that returns ErrorKind; implementation lives in unifs-support, enum lives in unifs-types.

### 7.4 Bus context

This crate does not assemble bus error context. Protocol maps code and kind to the three-field envelope; context is built there without raw provider text or secrets (technical-spec.md 4.3).

---

## 8. Configuration

| Parameter | Owner | In vault StorageConfig |
| --- | --- | --- |
| encryption_default | types StorageConfig | yes |
| container_segment_size_bytes | types StorageConfig | yes |
| vault_format_version | types StorageConfig | yes |
| All technical-spec.md 4.5 knobs (argon2, transport, compaction, etc.) | unifs-support AppConfig | no |
| Provider managed folder names | unifs-provider-gdrive constants | no |

ConfigChanged VaultOp patches only StorageConfig fields (discussion decision).

Changing encryption_default does not imply re-encryption of existing files (postcondition documented in unifs-vault and unifs-db specs).

---

## 9. Security and privacy

| Class | Allowed in vault CBOR types |
| --- | --- |
| Passwords, keys, recovery keys, OAuth tokens, authorization codes, plaintext file bytes | never |
| Local filesystem paths | never |
| Credential blobs | never |
| display_identifier | allowed; Debug redacts to display_identifier:[redacted] |
| Virtual file names | allowed; Debug shows name |
| inline_thumbnail | allowed; Debug shows thumbnail:[N bytes] |

Never logged via types::Error detail: full display_identifier, thumbnail bytes, provider_references values (codes may name field only).

---

## 10. External crates

| Crate | Role in unifs-types |
| --- | --- |
| serde | derives on public types |
| uuid | UUID identity newtypes |
| time | Timestamp construction and comparison helpers |
| thiserror | types::Error |
| ciborium | dev-dependency only for golden encode/decode tests |
| proptest | dev-dependency only |

No workspace crate dependencies. No zeroize or secrecy (no secret fields). No dependencies beyond this list without user approval per AGENTS.md.

---

## 11. Test plan

Ordered micro-features for TDD. Each ends with fmt, clippy, nextest for this crate.

| Order | Name | Spec section | Layer | Key cases |
| --- | --- | --- | --- | --- |
| 1 | error_kind_and_codes | 7 | unit | Nine kinds exist; codes immutable |
| 2 | error_mapping | 7 | unit | Sample of each parse/validate path maps to Integrity + code |
| 3 | vault_revision_types | 5.2 | unit, property | VaultRevision vs EnvelopeRevision distinct; Ord total |
| 4 | uuid_identity_types | 5.1, 5.2 | unit, property | Round-trip text and 16-byte CBOR; reject wrong lengths |
| 5 | fixed_id_types | 5.2 | unit | 32 hex lower/upper; reject 31 and 33 chars |
| 6 | provider_id_and_enums | 5.2 | unit | gdrive only; all status enums reject unknown |
| 7 | hash_and_timestamp_types | 5.3 | unit | Wrong digest length; ProviderTimestamp ordering with parse fallback |
| 8 | storage_config | 5.4, 5.12 | unit | Defaults; segment bounds; ConfigChanged patch |
| 9 | account_records | 5.5 | unit | References map bounds; redacted Debug |
| 10 | node_records | 5.6 | unit | Folder vs file required fields; name rules |
| 11 | part_records | 5.8 | unit | byte_length zero rejected |
| 12 | snapshot_header | 5.10 | unit | Single master; duplicate id rejected |
| 13 | vault_ops_accounts | 5.12 | unit, known-answer | Add/update/remove + golden hex per op |
| 14 | vault_ops_nodes | 5.12 | unit, known-answer | create/update/move/delete + affected_node_ids |
| 15 | vault_ops_parts_thumb_config | 5.12 | unit, known-answer | PartsSet list replace; ThumbnailSet 8192 bound; ConfigChanged |
| 16 | vault_ops_pending_rotation | 5.12 | unit, known-answer | Pending set/clear; rotation variants |
| 17 | minimal_snapshot_golden | 5.10, 12 | known-answer | Full fixture C CBOR hex stable encode |
| 18 | property_invariants | 6 | property | UUID round-trip; thumbnail max; hash lengths |

Coverage: 100% line coverage on all parse and validate_shape code paths; at least 85% line coverage on the crate overall (technical-spec.md 14).

---

## 12. Fixtures

| Asset | Location | Purpose |
| --- | --- | --- |
| minimal_snapshot.cbor.hex | crates/unifs-types/tests/fixtures/ | SnapshotPayload fixture C: master plus secondary plus backup account row, root folder, one file flagged, one folder subtree with deleting file, one part |
| vault_op_*.cbor.hex | crates/unifs-types/tests/golden/ | One golden per VaultOp variant group |
| README | crates/unifs-types/tests/fixtures/ | Describes canonical CBOR map ordering rule |

unifs-vault tests must decode logical payload through these types before applying container crypto (discussion decision). Vault crate adds separate goldens for compressed containers.

---

## 13. Done criteria

- Every public type and operation in sections 4 through 5 implemented and exported from the library root or documented public modules.
- Test-only helpers only behind test configuration.
- All micro-features in section 11 complete and passing.
- Workspace checks: cargo fmt, clippy with warnings denied, cargo nextest, dependency rules script pass.
- No unwrap, expect, or panic in non-test code; no unsafe.
- Dependency manifest matches section 10 exactly.
- specifications consistent with blueprint.md and technical-spec.md per maintainer review.

---

## 14. Decision log

| Topic | Decision | Who |
| --- | --- | --- |
| Purpose includes ErrorKind | yes | user Q1 C |
| No business logic in crate | yes | user Q2 C |
| Serde on vault domain types | yes | user Q3 B |
| Protocol thin; share IDs/enums | yes | user Q4 C |
| ProviderId in types | yes | user Q1 B topic 2 |
| Deps serde, uuid, time, thiserror | yes | user Q2 B topic 2 |
| Spec owns snapshot logical model | yes | user Q3 B topic 2 |
| Full VaultOp in phase 1 | yes | user Q4 B topic 2 |
| Node plus FileId alias | yes | user Q1 C topic 3 |
| Account roles master/secondary/backup | yes | user Q2 C topic 3 |
| VaultRevision vs EnvelopeRevision | yes | user Q3 B topic 3 |
| Separate status enums | yes | user Q4 C topic 3 |
| LocalRevision in db spec | defer | user Q3 B topic 3 |
| Fixed-length parse API | yes | user Q1 C topic 4 |
| validate_shape only | yes | user Q2 B topic 4 |
| VaultOp accessors | yes | user Q3 B topic 4 |
| Error codes in types | yes | user Q4 C topic 4 |
| UUID wire 16-byte | yes | user Q1 A topic 5 |
| ProviderHash with algorithm | yes | user Q2 B topic 5 |
| Timestamp split | yes | user Q3 C topic 5 |
| VaultOp patches on update | yes | user Q4 C topic 5 |
| ID ordering byte order | yes | user Q1 C topic 6 |
| Op list order opaque | yes | user Q2 A topic 6 |
| Golden split types vs vault | yes | user Q3 C topic 6 |
| Pending summary enum | yes | user Q4 A topic 6 |
| Error mapping to Integrity | yes | user Q1 C topic 7 |
| Trait in support | yes | user Q2 C topic 7 |
| Stable codes never renamed | yes | user Q3 C topic 7 |
| Structured error detail | yes | user Q4 B topic 7 |
| StorageConfig in vault | yes | user Q1 C topic 8 |
| ConfigChanged vault only | yes | user Q2 A topic 8 |
| AppConfig in support | yes | user Q3 A topic 8 |
| Folder names in provider-gdrive | yes | user Q4 C topic 8 |
| Security field bans | yes | user Q1 C topic 9 |
| Redact display in Debug | yes | user Q2 B topic 9 |
| Show virtual names in Debug | yes | user Q3 A topic 9 |
| Thumbnail Debug size only | yes | user Q4 B topic 9 |
| ciborium dev only | yes | user Q1 A topic 10 |
| thiserror in crate | yes | user Q2 A topic 10 |
| No zeroize | yes | user Q3 A topic 10 |
| proptest dev | yes | user Q4 A topic 10 |
| Test order kinds first | yes | user Q1 A topic 11 |
| VaultOp four groups | yes | user Q2 B topic 11 |
| Unit plus property plus golden | yes | user Q3 A topic 11 |
| Crate done includes all ops | yes | user Q4 B topic 11 |
| 8 KiB thumbnail cap | yes | proposal accepted in topic 11 |
| Fixtures under crate tests | yes | user Q1 A topic 12 |
| Fixture C scenario | yes | user Q2 C topic 12 |
| Hex golden files | yes | user Q3 B topic 12 |
| Vault decodes via types | yes | user Q4 B topic 12 |
| Public API B | yes | user Q1 B topic 13 |
| Coverage 100% parse validate | yes | user Q2 C topic 13 |
| Deps frozen A | yes | user Q3 A topic 13 |
| Lint policy B | yes | user Q4 B topic 13 |

---
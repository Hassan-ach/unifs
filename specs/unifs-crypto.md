# unifs-crypto

Crate specification for the key schedule, password envelope, recovery keys and copies, segmented container, application hashing, compressed vault objects, in-memory secrets, and the journaled key-operation state machines. Companion to technical-spec.md sections 3.1, 3.2, 3.3, 4.1, 4.3, 4.4, 4.5, 7.1 through 7.8, 10.1, 14 and 17 phase 2, and blueprint.md sections 4, 5, 7.1, 9, 15.1 and 15.3.

---

## 1. Purpose and boundaries

### 1.1 What this crate does

- Implements the key schedule of technical-spec.md 7.2, including the Argon2id password derivation, HKDF-SHA256 separation labels, recovery lookup ID, recovery copy key, and per-file key.
- Implements the fixed envelope format of technical-spec.md 7.3: header encoding, body encoding, sealing, and opening.
- Implements recovery keys (payload, checksum, Crockford Base32 text) and recovery copies per technical-spec.md 7.4 and blueprint.md 4.5.
- Implements the single segmented container of technical-spec.md 7.5 for file contents, vault snapshots and change records, including STREAM segment construction, stored-size arithmetic, exact stored-range math for partial reads, and truncation detection.
- Implements the application hash (BLAKE3 over stored bytes) of technical-spec.md 7.6 and the zstd pre-encryption compression of vault objects from 7.5.
- Defines zeroizing in-memory secret types for keys and recovery keys, with redacted `Debug`, and the CBOR key blob that technical-spec.md 7.7 stores in the credential store.
- Defines the three pure journaled key-operation state machines of technical-spec.md 7.8 with typed effects and explicit crash behavior.
- Maps every failure to the stable error model of technical-spec.md 4.3.

### 1.2 What this crate must never do

- Perform I/O: no network, filesystem, database, credential store, browser, OS clock or OS CSPRNG access. Randomness arrives through `unifs_support::Rng`; this crate never calls `getrandom` or `rand` (technical-spec.md 4.1, 7.1).
- Own the vault encoding, snapshot payloads, change records, placement, providers, database, synchronization or the message bus.
- Define the vault-replicated `StorageConfig` or load `config.toml`; it receives the Argon2 policy and limits and the zstd level from configuration values owned by `unifs-support` and `unifs-app` (technical-spec.md 4.5).
- Log anything. No `tracing` dependency exists here, so no secret can reach a log line from this crate.
- Use `unsafe`, `unwrap`, `expect` or `panic` outside tests (AGENTS.md, technical-spec.md 4.1).
- Change the binary formats, constants or golden bytes without a specification change.

---

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What crosses the boundary |
| --- | --- | --- |
| Depends on (workspace) | `unifs-types` | `VaultId`, `FileId`, `BindingId`, `LookupId`, `KeyVersion`, `EnvelopeRevision`, `AppHash`, `StorageConfig` segment bound |
| Depends on (workspace) | `unifs-support` | `Rng`, `AppConfig`, `argon2_bounds`, `ErrorKindOf` trait target kind |
| Depended on by | `unifs-vault` | Envelope open/seal, key blob, container for snapshots and change records, compression |
| Depended on by | `unifs-storage` | Container for file contents, stored-size and range math, hashing, per-file key derivation |
| Depended on by | `unifs-sync`, `unifs-app` | Key operations, recovery copies, recovery key text, journals |
| Must not depend on | any `unifs-provider-*`, `unifs-ui-*`, `unifs-db`, `unifs-testkit` | technical-spec.md 3.2; testkit remains a dev-only helper elsewhere |

### 2.2 Parent document sections

| Section | Role in this spec |
| --- | --- |
| technical-spec.md 3.1, 3.2 | Responsibility row and dependency rules |
| technical-spec.md 3.3 | The approved external crate list |
| technical-spec.md 4.1 | Injected time and randomness, pure decision logic, no panicking |
| technical-spec.md 4.3 | Stable error kinds and codes |
| technical-spec.md 4.4 | Redaction and never-logged values |
| technical-spec.md 4.5 | Argon2 defaults and accepted ranges, segment size, zstd level |
| technical-spec.md 7.1 through 7.8 | Every format, derivation and state machine implemented here |
| technical-spec.md 10.1 | Exact stored size feeds placement |
| technical-spec.md 14 | Test layers: unit, property, known-answer, security, fuzz targets |
| technical-spec.md 17 phase 2 | Build order and first tests |

Out of scope here: vault object naming and encoding (8), provider contract (6), storage pipeline (10), sync (11), device flows (12), bus shapes (5).

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| Vault Key | 256-bit random key protecting vault objects; carries a `KeyVersion`; may be rotated; used directly as the container key for vault objects |
| File Key | 256-bit random root key for encrypted files; carries a `KeyVersion`; per-file keys derive from it; never rotated in v1 |
| Versioned key | One `KeyVersion` plus one 32-byte key |
| Envelope | The `UNFE` object holding the versioned key lists encrypted under a password-derived key |
| Envelope revision | `EnvelopeRevision` carried in the envelope header and authenticated |
| Recovery key | 35-byte payload (version byte, 32 random bytes, 2 checksum bytes) shown as Crockford Base32 text |
| Lookup ID | 16-byte HKDF output naming a recovery copy object; hex is the object name |
| Recovery copy | `UNFR` object holding the same CBOR key lists encrypted under a recovery copy key |
| Container | The single `UNFC` segmented format for file contents, snapshots and change records |
| Segment | One XChaCha20-Poly1305 ciphertext (plaintext chunk plus 16-byte tag) at a STREAM counter index |
| Stored size | Exact cloud object size of a container: fixed header plus plaintext plus one tag per segment |
| Binding | Content type, 16-byte binding ID and 8-byte binding number authenticated in the container header |
| Key blob | Unencrypted CBOR of the versioned key lists stored in the OS credential store |
| Key operation journal | Persisted state of password change, Vault Key rotation, or recovery-set replacement |

---

## 4. Public contract

All operations are pure unless marked; the only permitted side effects are filling caller-provided buffers through the injected `Rng` and writing output bytes. Errors are `crypto::Error` from section 7. Secret inputs and outputs are the types of section 4.9.

### 4.1 Key schedule

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| argon2_policy_from_config | `AppConfig` reference | Argon2 policy (memory KiB, iterations, parallelism) | Config already validated by support | Equals the three argon2 accessors | none |
| argon2_limits_from_config | `AppConfig` reference | Accepted memory, iteration and parallelism ranges | Config validated | Equals `argon2_bounds` | none |
| validate_argon2_policy | Policy, limits | Success | — | Every field inside its inclusive range; failure before any derivation | crypto.integrity.kdf_bounds |
| derive_envelope_key | Password bytes, 16-byte salt, policy, limits | 32-byte secret key | Policy validated | Argon2id v1.3 output 32 bytes, then HKDF-SHA256 with label `unifs/envelope/v1` and empty salt; deterministic for equal inputs | crypto.integrity.kdf_bounds, crypto.rng.entropy_unavailable |
| derive_recovery_lookup | Recovery key reference | 16-byte `LookupId` | Payload valid | HKDF-SHA256 with label `unifs/recovery/lookup/v1` and empty salt | crypto.internal.derivation |
| derive_recovery_copy_key | Recovery key reference | 32-byte secret key | Payload valid | HKDF-SHA256 with label `unifs/recovery/enc/v1` and empty salt | crypto.internal.derivation |
| derive_file_key | File Key reference, `FileId`, `KeyVersion` | 32-byte secret key | Version non-zero | HKDF-SHA256, salt = 16 file-ID bytes, info = `unifs/file/v1` followed by the version as 4 big-endian bytes | crypto.integrity.key_version |
| vault_object_key | Vault Key reference | Same key bytes | — | Vault objects use the Vault Key directly; the container header is the AAD, not a derivation input | none |

HKDF-SHA256 is used with an all-zero salt of hash length for every label that states "empty salt" (RFC 5869 behaviour when no salt is supplied). Labels are ASCII without a terminator. The envelope key is the only derivation that passes through Argon2id.

### 4.2 Envelope

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| seal_envelope | Password, `EnvelopeRevision`, key lists, policy, limits, `Rng` | Envelope bytes | Key-list shape valid; policy in limits | 67-byte header plus ciphertext; salt and nonce drawn from the Rng; AAD is the complete 67-byte header; revision authenticated | crypto.integrity.envelope_shape, crypto.integrity.kdf_bounds, crypto.rng.entropy_unavailable |
| open_envelope | Password, envelope bytes, limits | Opened envelope: revision and key lists | Envelope length at least 67 and at most the fixed maximum | Header fields validated in the order of section 6.1 before any Argon2 work; body authenticated, decoded, shape-validated, no trailing bytes | crypto.integrity.magic, crypto.integrity.format_version, crypto.integrity.truncated, crypto.integrity.kdf_id, crypto.integrity.kdf_bounds, crypto.integrity.body_too_large, crypto.integrity.aead, crypto.integrity.cbor, crypto.integrity.envelope_shape |
| envelope_header | Envelope bytes | Parsed unauthenticated header view | Length at least 67 | Exposes magic check result, version, revision, KDF id and parameters, salt, nonce; never allocates from header values | crypto.integrity.magic, crypto.integrity.format_version, crypto.integrity.truncated, crypto.integrity.kdf_id |

The envelope has no unauthenticated use beyond the header view: the header view is only for selecting the right revision and showing derivation parameters. Opening requires the password and authenticates everything.

### 4.3 Recovery keys and copies

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| generate_recovery_key | `Rng` | Recovery key | — | Version byte 1, 32 random bytes, 2 checksum bytes; payload zeroized on drop | crypto.rng.entropy_unavailable |
| recovery_key_from_secret | 32 secret bytes | Recovery key | — | Prepends version 1 and appends the checksum | none |
| recovery_key_from_payload | 35 bytes | Recovery key | — | Checksum re-verified | crypto.recovery.checksum, crypto.recovery.version |
| encode_recovery_key | Recovery key reference | Text | — | 56 Crockford symbols in 14 dash-separated groups of 4 | none |
| parse_recovery_key | Text | Recovery key | — | Case-insensitive, dashes and ASCII whitespace ignored, `O`/`o` to zero, `I`/`i`/`L`/`l` to one, exactly 56 symbols, checksum verified; no network access | crypto.recovery.invalid_length, crypto.recovery.invalid_char, crypto.recovery.checksum, crypto.recovery.version |
| lookup_id_hex | Recovery key reference | 32 lowercase hex characters | — | Derives the lookup ID and formats it | crypto.internal.derivation |
| recovery_checksum | First 33 payload bytes | 2-byte checksum | — | First two BLAKE3 bytes in output order | none |
| recovery_key_secret | Recovery key reference | Shared 32-byte secret slice | Payload valid | Excludes version and checksum bytes | none |
| seal_recovery_copy | Key lists, recovery key, `Rng` | Recovery copy bytes | Key-list shape valid | `UNFR` header with fresh 24-byte nonce; AAD is the 30-byte header; body is the same CBOR schema as the envelope body | crypto.integrity.envelope_shape, crypto.rng.entropy_unavailable |
| open_recovery_copy | Copy bytes, recovery key | Key lists | Copy length bounds | Header, AEAD, CBOR and shape validated; wrong key fails as integrity | crypto.integrity.magic, crypto.integrity.format_version, crypto.integrity.truncated, crypto.integrity.body_too_large, crypto.integrity.aead, crypto.integrity.cbor, crypto.integrity.envelope_shape |

### 4.4 Key lists and credential-store blob

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| EnvelopeKeys::new | Vault list, file list | Key lists | Vault list length 1 to 2, file list length exactly 1, versions non-zero and unique per list, every key 32 bytes | Immutable; secret material zeroized on drop; no `Clone` | crypto.integrity.envelope_shape |
| EnvelopeKeys::vault_keys | Key lists | Slice of versioned keys | — | Order preserved as supplied; the last entry is the newest version by convention | none |
| EnvelopeKeys::file_keys | Key lists | Slice of versioned keys | — | Exactly one entry in v1 | none |
| EnvelopeKeys::key_for_version | Key lists, purpose, `KeyVersion` | Secret key reference | Version must exist in that list | Purpose selects the vault or file list | crypto.integrity.key_version |
| encode_keys_blob | Key lists | Secret CBOR bytes | Shape valid | Same schema and canonical field order as the envelope body; size at most 4096; zeroized on drop | crypto.integrity.envelope_shape |
| decode_keys_blob | CBOR bytes | Key lists | Length at most 4096 | Shape validated exactly as the envelope body; no trailing bytes; no unknown fields | crypto.integrity.cbor, crypto.integrity.envelope_shape |

### 4.5 Container

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| ContainerHeader::new | Content type, `KeyVersion`, segment size, `BindingId`, binding number, `Rng` | Header | Segment size 1 to 16777216 bytes; key version non-zero | Fresh 19-byte nonce prefix from the Rng; immutable header | crypto.integrity.segment_size, crypto.integrity.key_version, crypto.rng.entropy_unavailable |
| ContainerHeader::encode | Header | 57 bytes | — | Exact layout of section 5.5 | none |
| ContainerHeader::decode | Bytes | Header | First 57 bytes present | Version 1, content type 1 to 3, segment size in bounds, key version non-zero; rejects before allocating | crypto.integrity.truncated, crypto.integrity.magic, crypto.integrity.format_version, crypto.integrity.content_type, crypto.integrity.segment_size, crypto.integrity.key_version |
| ContainerHeader::verify_binding | Header, content type, `BindingId`, binding number | Success | — | All three equal the header; caller-side protection against object swapping | crypto.integrity.binding |
| encrypt_container | Secret key, header, plaintext | Container bytes | Segment size in bounds; plaintext length fits the segment counter and `u64` stored-size arithmetic | Header then segments; last segment flagged; exact stored size of section 5.5 | crypto.integrity.segment_size, crypto.integrity.container_too_large |
| decrypt_container | Secret key, container bytes | Plaintext | At least 57 bytes and at least one segment | Header validated; every segment authenticated; last flag exactly on the final segment; no trailing bytes; allocation bounded by ciphertext length | crypto.integrity.truncated, crypto.integrity.magic, crypto.integrity.format_version, crypto.integrity.content_type, crypto.integrity.segment_size, crypto.integrity.key_version, crypto.integrity.aead, crypto.integrity.segment_length, crypto.integrity.segment_order |
| segment_count | Plaintext length, segment size | Count | Segment size in bounds | Rounded up, never less than one | crypto.integrity.segment_size, crypto.integrity.container_too_large |
| container_stored_size | Plaintext length, segment size | Exact stored size | — | 57 plus plaintext plus 16 per segment with checked arithmetic | crypto.integrity.segment_size, crypto.integrity.container_too_large |
| segment_plaintext_len | Plaintext length, segment index, segment size | Plaintext bytes in that segment | Index below the count | Last segment may be empty only when the plaintext is empty | crypto.integrity.segment_order |
| segments_covering | Start offset, length, plaintext length, segment size | First and last segment, or none for an empty request | Range inside the plaintext | First index is start divided by segment size rounded down; last covers the final requested byte | crypto.integrity.segment_order |
| stored_range_for_segments | First and last segment, plaintext length, segment size | Stored offset and length | Range inside the plaintext | Offset is 57 plus index times (segment size plus 16); length covers full segments and the final partial segment including its tag | crypto.integrity.segment_order |
| decrypt_segment | Secret key, header, segment index, last flag, ciphertext with tag | Secret plaintext | Ciphertext length matches the flag rule | Authenticates with the nonce of section 5.6; a flag mismatch fails | crypto.integrity.aead, crypto.integrity.segment_length |
| ContainerEncoder::new | Secret key, header | Encoder | Segment size in bounds; key version non-zero | Owns a copy of the key until dropped; the header is emitted once | crypto.integrity.segment_size, crypto.integrity.key_version |
| ContainerEncoder::push | Plaintext chunk | Stored chunk | Not finished | Emits the header on the first output; seals every whole segment except the one last buffered segment, each full and non-final | crypto.integrity.container_too_large, crypto.integrity.aead |
| ContainerEncoder::finish | — | Final stored chunk | Not finished | Emits the header when it was not emitted yet and seals one final segment, possibly empty | crypto.integrity.container_too_large, crypto.integrity.segment_order, crypto.integrity.aead |
| ContainerDecoder::new | Secret key | Decoder | — | Owns a copy of the key until dropped | none |
| ContainerDecoder::push | Stored chunk | Authenticated plaintext chunk | Not finished | Decodes the header from the first bytes that complete it, authenticates every whole segment beyond the one last buffered segment, and buffers at most one segment | all container errors |
| ContainerDecoder::finish | — | Final plaintext chunk | Not finished; header seen; at least one segment byte present | Authenticates the final segment with the last flag and rejects trailing bytes | crypto.integrity.truncated, crypto.integrity.segment_length, crypto.integrity.segment_order, crypto.integrity.aead, other container errors |
| read_plaintext_range | Secret key, header, plaintext length, container object bytes, start, length | Secret plaintext range | Range inside the plaintext; object length equals the exact stored size; decoded header equals the supplied header | Convenience wrapper: validates the full object, then delegates to `read_plaintext_range_stored` with stored start zero | all container errors, crypto.integrity.binding, crypto.integrity.segment_order |
| read_plaintext_range_stored | Secret key, decoded header, plaintext length, stored start, stored byte slice, start, length | Secret plaintext range | Range inside the plaintext; the supplied slice covers the computed covering-segment region | Decrypts only the covering segments; verifies the last flag when the final segment is covered; returns exactly the requested bytes; a missing byte fails as truncated | all container errors, crypto.integrity.segment_order, crypto.integrity.truncated |

### 4.6 Compression and hashing

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| compress_vault_object | Plaintext bytes, zstd level | Compressed bytes | Level 1 to 22 | Deterministic for equal input, level and library version | crypto.integrity.compression_level, crypto.integrity.compression |
| decompress_vault_object | Compressed bytes, maximum output length | Plaintext bytes | Maximum length supplied by caller | Never produces more than the maximum; corrupt input rejected; no allocation above the maximum | crypto.integrity.compression, crypto.integrity.compression_bound |
| hash_stored_bytes | Byte slice | `AppHash` with 32 bytes | — | BLAKE3 over exactly those bytes | none |
| StoredBytesHasher::new | — | Incremental hasher | — | — | none |
| StoredBytesHasher::update | Byte slice | — | — | Feeds bytes in order | none |
| StoredBytesHasher::finalize | Hasher | `AppHash` | — | Equals hash_stored_bytes over the concatenation of all updates | none |

### 4.7 Key-operation journals

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| PasswordChangeJournal::start | — | Journal in Started plus effect UploadNewEnvelope | — | Initial state of section 6.4 | none |
| PasswordChangeJournal::apply | Event | Effect | Event valid for the current state | Section 6.4 transition table; state updated; conflict retries from Started | crypto.journal.invalid_transition |
| PasswordChangeJournal::resume | — | Effect | — | Returns the effect for the persisted state; Started re-reads the envelope before retrying | none |
| RotationJournal::start | — | Journal in Started plus effect UploadDualKeyEnvelope | — | Initial state of section 6.5 | none |
| RotationJournal::apply | Event | Effect | Event valid for the current state | Section 6.5 transition table; strictly forward | crypto.journal.invalid_transition |
| RotationJournal::resume | — | Effect | — | Returns the next action for the persisted state; never stores a key | none |
| RecoveryReplacementJournal::start | Five `LookupId` values | Journal in Generated plus effect UploadNewCopies | Exactly five distinct lookup IDs | Stores lookup IDs only, never recovery keys | crypto.journal.recovery_set_shape |
| RecoveryReplacementJournal::apply | Event | Effect | Event valid for the current state | Section 6.6 transition table; no rollback after UserConfirmed | crypto.journal.invalid_transition |
| RecoveryReplacementJournal::after_crash | — | Crash decision | — | Before UserConfirmed: roll back and delete new copies. From UserConfirmed onward: resume forward | none |
| RecoveryReplacementJournal::lookup_ids | — | Slice of lookup IDs | — | New set only; never any recovery key | none |

---

## 5. Data and formats

All multi-byte integers are big-endian. There is no alignment or padding.

### 5.1 Envelope object

| Offset | Size | Field | Value |
| --- | --- | --- | --- |
| 0 | 4 | magic | ASCII `UNFE` |
| 4 | 2 | format version | 1 |
| 6 | 8 | revision | `EnvelopeRevision` as u64 |
| 14 | 1 | KDF id | 1 (Argon2id v1.3) |
| 15 | 4 | memory | KiB |
| 19 | 4 | iterations | count |
| 23 | 4 | parallelism | count |
| 27 | 16 | salt | random from the Rng |
| 43 | 24 | body nonce | random from the Rng |
| 67 | variable | body | XChaCha20-Poly1305 ciphertext plus 16-byte tag |

Header constant: 67 bytes. Body minimum: 16 bytes (tag). Body maximum: 4096 bytes including the tag. AAD: all 67 header bytes. The nonce is inside the AAD and is also the AEAD nonce.

### 5.2 Key-list CBOR body

| Level | Field | Type | Rule |
| --- | --- | --- | --- |
| Map | `vault_keys` | array of entries | 1 to 2 entries |
| Map | `file_keys` | array of entries | exactly 1 entry |
| Entry | `version` | unsigned integer | non-zero, unique within its list |
| Entry | `key` | byte string | exactly 32 bytes |

Field order in the map is `vault_keys` then `file_keys`; entry order is `version` then `key`. Unknown fields are rejected in v1. Trailing bytes after one complete CBOR item are rejected. Vault list order is preserved; rotation writes the old version first and the new version second. The same schema is used for the envelope body, recovery copy body, and credential-store key blob (section 4.4).

### 5.3 Recovery key

| Part | Size | Detail |
| --- | --- | --- |
| version | 1 | 1 |
| secret | 32 | random from the Rng |
| checksum | 2 | first two bytes of BLAKE3 over the preceding 33 bytes, appended in hash output order |

Payload is 35 bytes = 280 bits. Text encoding is Crockford Base32 with alphabet `0123456789ABCDEFGHJKMNPQRSTVWXYZ` over the 280-bit payload most-significant bit first, giving exactly 56 symbols. Display form is 14 groups of 4 separated by dashes (69 characters). Parsing strips dashes and ASCII whitespace, is case-insensitive, maps `O`/`o` to `0` and `I`/`i`/`L`/`l` to `1`, rejects any other symbol including `U`, requires exactly 56 symbols, and verifies version and checksum. A malformed key is rejected locally before any lookup.

### 5.4 Recovery copy object

| Offset | Size | Field | Value |
| --- | --- | --- | --- |
| 0 | 4 | magic | ASCII `UNFR` |
| 4 | 2 | format version | 1 |
| 6 | 24 | nonce | random from the Rng |
| 30 | variable | body | XChaCha20-Poly1305 ciphertext plus tag of the section 5.2 CBOR |

Header constant: 30 bytes. Body maximum: 4096 bytes including the tag. AAD: all 30 header bytes. The copy key is derived from the recovery key as in section 4.1; the object name is the lowercase hex lookup ID of 32 characters.

### 5.5 Container object

| Offset | Size | Field | Value |
| --- | --- | --- | --- |
| 0 | 4 | magic | ASCII `UNFC` |
| 4 | 1 | container version | 1 |
| 5 | 1 | content type | 1 file, 2 snapshot, 3 change record |
| 6 | 4 | key version | `KeyVersion` as u32, non-zero |
| 10 | 4 | segment size | plaintext bytes per segment, 1 to 16777216 |
| 14 | 16 | binding id | file ID or vault ID |
| 30 | 8 | binding number | 0 for files, revision for vault objects |
| 38 | 19 | stream nonce prefix | random from the Rng |
| 57 | variable | segments | one or more ciphertexts with tags |

Header constant: 57 bytes. AAD for every segment: the complete 57-byte header. There is no separate trailer.

Stored size rules:

- Segment count is `max(1, ceil(plaintext length / segment size))`; an empty plaintext is one empty segment.
- Stored size is 57 plus plaintext length plus 16 times the segment count, computed with checked arithmetic.
- All segment ciphertexts except the last have exactly segment size plus 16 bytes; the last has its remaining plaintext bytes plus 16 tag bytes.
- Segment start offset in the stored object is 57 plus index times (segment size plus 16).
- Encrypt-then-split is a storage-engine concern: this crate produces the contiguous container, as one buffer or as an incrementally produced stream whose concatenation is identical; part boundaries need not align with segments.

### 5.6 STREAM segment nonce

| Part | Size | Value |
| --- | --- | --- |
| prefix | 19 | container header nonce prefix |
| counter | 4 | segment index as u32 big-endian |
| last flag | 1 | 1 for the final segment, 0 otherwise |

Total nonce: 24 bytes. Segment index must fit u32; a plaintext requiring more segments is rejected as too large. A segment authenticated with the wrong flag fails, which makes removal of the final segment, duplication, reordering, or extension detectable during a full read.

Partial reads fetch the segments covering the requested plaintext range, starting at the stored offset of the first covering segment. Only those segments are authenticated. If the final segment is among them, its last flag is verified. A partial read deliberately cannot detect damage in segments it did not fetch; the storage engine verifies the rest during later accesses (technical-spec.md 10.3).

### 5.7 Binding rules

The binding id is the file ID (16 bytes) for file contents and the vault ID for snapshots and change records. The binding number is zero for files and the vault revision for vault objects, which prevents swapping two valid objects encrypted under the same key. Because the header is AAD, modifying any header field breaks authentication; `verify_binding` additionally compares the decoded fields with the caller's expectation, because a wholesale object swap with a matching key would authenticate.

### 5.8 Compression

Vault objects are compressed with zstd before the container is sealed; file contents are never compressed. Level comes from `compression.zstd_level` (1 to 22, default 3). Decompression requires a caller-supplied maximum output length and rejects any stream that would exceed it, so an untrusted compressed object cannot force unbounded allocation. Compression is applied by the vault layer, outside the container bytes; this crate exposes the primitives and does not couple them to the container.

### 5.9 Application hash

BLAKE3 over the stored bytes: ciphertext for encrypted objects, plaintext for unencrypted ones. The digest is 32 bytes and is carried as `unifs_types::AppHash`. The incremental hasher exists so the storage pipeline can compute the hash while streaming without buffering the object.

---

## 6. Behavior

### 6.1 Envelope open order

1. Length at least 67 and at most 67 plus 4096; otherwise truncated or body-too-large.
2. Magic; then format version; then KDF id.
3. KDF parameters against the supplied accepted ranges. Rejection happens before any Argon2 memory is reserved or derivation starts.
4. Derive the envelope key and open the body. Authentication failure is `crypto.integrity.aead`.
5. Decode CBOR with a 4096-byte cap, reject trailing bytes, reject unknown fields.
6. Validate the key-list shape.
7. Return the revision and key lists.

No step logs, formats or echoes password, salt, nonce or key bytes.

### 6.2 Container read order

1. Length at least 57 plus 16; otherwise truncated.
2. Magic, container version, content type, key version, segment size. Segment size is bounded before any segment allocation.
3. Remaining ciphertext length converted to a segment plan: while more than segment size plus 16 bytes remain, the next segment must be exactly full and non-final; the final length must be between 16 and segment size plus 16.
4. Each segment authenticated with its counter and flag in order.
5. Plaintext appended; allocation bounded by ciphertext length.
6. Any failure stops at the failing segment; `decrypt_container` returns no partial plaintext. The streaming decoder delivers only authenticated segments and buffers at most one segment, so a failure stops at the failing segment after earlier segments were already delivered.
7. The concatenation of every chunk produced by an encoder equals the single buffer produced by `encrypt_container` for the same header and plaintext.

### 6.3 Bounds and overflow

- Envelope body and key blob: 4096 bytes maximum, including the CBOR item.
- Recovery copy body: 4096 bytes maximum, including tag.
- Segment size: 1 to 16777216 bytes inclusive, independent of the vault's configured default.
- Segment counter: u32; a plaintext needing more than 4294967295 segments is rejected.
- Stored size and range arithmetic uses checked operations and fails with container-too-large on overflow.
- Every decoder validates lengths before allocating output, and allocates at most the input length (plus fixed header) for container plaintext.
- `read_plaintext_range` and `read_plaintext_range_stored` compute offsets with checked arithmetic and reject any range outside the supplied plaintext length. The stored variant also rejects a slice that does not cover the computed region, so a caller cannot decrypt from a gap.

### 6.4 Password change journal

States: Started, NewEnvelopeUploaded, Done.

| Current | Event | Next | Effect |
| --- | --- | --- | --- |
| Started | EnvelopeUploaded | NewEnvelopeUploaded | FinishPasswordChange |
| Started | EnvelopeRevisionConflict | Started | RereadEnvelopeAndRetry |
| NewEnvelopeUploaded | Finish | Done | None |
| Done | any | — | invalid transition |
| any other | any | — | invalid transition |

`resume` in Started returns UploadNewEnvelope, in NewEnvelopeUploaded returns FinishPasswordChange, in Done returns None. A conflict never loses the old envelope; the retry re-reads the current revision and writes a higher one.

### 6.5 Vault Key rotation journal

States in order: Started, DualKeyEnvelopeUploaded, NewSnapshotWritten, OldKeyObjectsRemoved, SingleKeyEnvelopeUploaded, RecoverySetReplaced, Done.

| Current | Event | Next | Effect |
| --- | --- | --- | --- |
| Started | DualKeyUploaded | DualKeyEnvelopeUploaded | WriteNewSnapshot |
| DualKeyEnvelopeUploaded | SnapshotWritten | NewSnapshotWritten | DeleteOldKeyObjects |
| NewSnapshotWritten | OldKeyObjectsRemoved | OldKeyObjectsRemoved | UploadSingleKeyEnvelope |
| OldKeyObjectsRemoved | SingleKeyUploaded | SingleKeyEnvelopeUploaded | ReplaceRecoverySet |
| SingleKeyEnvelopeUploaded | RecoverySetReplaced | RecoverySetReplaced | FinishRotation |
| RecoverySetReplaced | Finish | Done | None |
| Done | any | — | invalid transition |
| any other | any | — | invalid transition |

`resume` returns the same effect as the next step from the persisted state: UploadDualKeyEnvelope, WriteNewSnapshot, DeleteOldKeyObjects, UploadSingleKeyEnvelope, ReplaceRecoverySet, FinishRotation, None. The journal never stores the new Vault Key; a resume reads it from the dual-key envelope, which always opens the vault as it currently stands. Old-key objects are deleted, not re-encrypted.

### 6.6 Recovery-set replacement journal

States: Generated, NewCopiesUploaded, EnvelopeUploaded, UserConfirmed, OldCopiesDeleted, Done, RolledBack.

| Current | Event | Next | Effect |
| --- | --- | --- | --- |
| Generated | NewCopiesUploaded | NewCopiesUploaded | UploadNewEnvelopeIfChanged |
| NewCopiesUploaded | EnvelopeUploaded | EnvelopeUploaded | ShowKeysForConfirmation |
| NewCopiesUploaded | EnvelopeUnchanged | NewCopiesUploaded | ShowKeysForConfirmation |
| NewCopiesUploaded or EnvelopeUploaded | UserConfirmed | UserConfirmed | DeleteOldCopies |
| UserConfirmed | OldCopiesDeleted | OldCopiesDeleted | FinishRecoveryReplacement |
| OldCopiesDeleted | Finish | Done | None |
| Generated, NewCopiesUploaded, EnvelopeUploaded | Abort | RolledBack | DeleteNewCopies |
| UserConfirmed or later | Abort | — | invalid transition; forward-only |
| any other | any | — | invalid transition |

`after_crash` returns RollBackAndDeleteNewCopies for Generated, NewCopiesUploaded and EnvelopeUploaded, and Resume with the state's forward effect for UserConfirmed, OldCopiesDeleted and Done. RolledBack and Done are terminal. This matches blueprint.md 4.7: until user confirmation the old set still works; after confirmation the replacement only rolls forward.

### 6.7 Immutability, concurrency and crash points

- Headers, key lists, recovery keys and journals are immutable value types except that journals advance through explicit `apply` calls; there is no interior mutability.
- Secret types are move-only where practical, expose shared slices only while alive, and zeroize on drop. They are `Send` and `Sync` when their contents are.
- RNG access requires exclusive borrow for the duration of a call. No clock is used anywhere in this crate.
- Crash points exist at every journal state; section 4.7 and 6.4 through 6.6 define the resume or rollback result for each. Container, envelope and recovery-copy decoders are total over arbitrary bytes: they either return a value or a typed error.

---

## 7. Errors

### 7.1 Error type

One `thiserror` enum, `crypto::Error`, carries only a stable code (the display string) and, where useful, safe numeric context such as a segment index. It never carries passwords, keys, recovery-key text, plaintext, nonces or salts. `code()` returns the static string; `stable_kind()` returns one of the nine kinds of technical-spec.md 4.3; `ErrorKindOf` is implemented for it.

### 7.2 Catalog

| Code | Kind | Situation |
| --- | --- | --- |
| crypto.integrity.magic | Integrity | Wrong object magic |
| crypto.integrity.format_version | Integrity | Unsupported object or container version |
| crypto.integrity.truncated | Integrity | Fixed header, tag, or minimum body missing |
| crypto.integrity.kdf_id | Integrity | Unknown password KDF identifier |
| crypto.integrity.kdf_bounds | Integrity | Argon2 parameters outside accepted ranges or not constructible |
| crypto.integrity.body_too_large | Integrity | Envelope or recovery copy body above 4096 bytes |
| crypto.integrity.aead | Integrity | Authentication tag mismatch |
| crypto.integrity.cbor | Integrity | Body is not valid CBOR for the schema |
| crypto.integrity.envelope_shape | Integrity | Key-list rules violated: counts, key length, duplicate version, trailing bytes, unknown field |
| crypto.integrity.key_version | Integrity | Key version missing from a list, or zero where forbidden |
| crypto.integrity.content_type | Integrity | Container content type outside 1 to 3 |
| crypto.integrity.segment_size | Integrity | Segment size outside 1 to 16777216 |
| crypto.integrity.segment_length | Integrity | Segment ciphertext length inconsistent with its position |
| crypto.integrity.segment_order | Integrity | Segment index, range, or plaintext length inconsistent |
| crypto.integrity.binding | Integrity | Decoded binding does not match the caller's expectation |
| crypto.integrity.container_too_large | Bug | Caller supplied a plaintext or size the format cannot represent |
| crypto.integrity.compression | Integrity | zstd stream corrupt or not decodable |
| crypto.integrity.compression_bound | Integrity | Decompressed output would exceed the caller's maximum |
| crypto.integrity.compression_level | Bug | zstd level outside 1 to 22 |
| crypto.recovery.invalid_length | UserActionRequired | Recovery text does not contain exactly 56 symbols |
| crypto.recovery.invalid_char | UserActionRequired | Symbol outside Crockford Base32 and its aliases |
| crypto.recovery.checksum | UserActionRequired | Recovery payload checksum mismatch |
| crypto.recovery.version | UserActionRequired | Unsupported recovery payload version |
| crypto.journal.invalid_transition | Bug | Event not valid for the current journal state |
| crypto.journal.recovery_set_shape | Bug | Recovery-set journal not given exactly five distinct lookup IDs |
| crypto.internal.derivation | Bug | HKDF expansion failed for an internally fixed output length |
| crypto.rng.entropy_unavailable | Bug | Injected Rng failed |

Envelope, container and recovery-copy bytes come from untrusted storage, so their failures are Integrity. A mistyped recovery key is local user input, so its failures are UserActionRequired. Caller misuse that the format cannot express and injected-component failure are Bug.

### 7.3 Bus boundary

This crate does not assemble the three-field bus error envelope; `unifs-protocol` maps the code and kind. Context passed upward is limited to numeric or enum fields and never includes secret bytes or untrusted text.

---

## 8. Configuration

| Concern | Owner | Detail |
| --- | --- | --- |
| Argon2 memory, iterations, parallelism for new envelopes | `unifs-support` `AppConfig`, injected as a policy value | Defaults 65536 KiB, 3, 4 (technical-spec.md 4.5) |
| Accepted Argon2 ranges | `unifs-support::argon2_bounds` | 19456 to 524288 KiB, 2 to 10 iterations, 1 to 16 parallelism |
| Segment size per object | `unifs-types` `StorageConfig`, passed by the vault or storage caller | Default 1 MiB; format bound 1 to 16777216 bytes |
| zstd level | `unifs-support` `AppConfig` | Default 3, accepted 1 to 22 |
| Decompression maximum | Caller (vault or storage) | Chosen from the object's recorded or expected plaintext size; never unbounded |
| Recovery set size | Format constant from blueprint.md 4.5 | Exactly five |

No tunable is hard-coded in decision logic. The only literals in logic are format constants: magics, version numbers, header sizes, label bytes, the 4096 body cap, the segment counter width, and the recovery payload and text lengths.

---

## 9. Security and privacy

| Rule | Detail |
| --- | --- |
| In-memory secrets | Keys, recovery-key payloads and key blobs live in zeroizing types with redacted `Debug`; temporary key buffers are zeroized before return |
| Never logged | Passwords, keys, recovery keys and their text, salts, nonces, plaintext, and key blobs; this crate has no logging dependency |
| Never stored by this crate | Nothing is persisted; journals are values the caller stores, and they contain lookup IDs and states only |
| Authentication | Every object body is XChaCha20-Poly1305 authenticated; the header is AAD; the container last flag prevents undetected truncation of the final segment |
| Independent derivations | Envelope, recovery lookup, recovery copy and per-file keys use distinct HKDF labels or distinct salts; the lookup ID cannot be used as a key and the copy key cannot be computed from the lookup ID |
| Nonce policy | Fresh random 24-byte nonces for envelopes, recovery copies and the container prefix; STREAM counters provide per-segment uniqueness; a nonce is never reused within a key and object |
| Untrusted input | All headers, bodies, containers and compressed objects are length-checked before allocation and schema-checked before use |
| Timing | Tag comparison is delegated to the AEAD implementation; recovery-key checksum comparison is constant-time over the two bytes; recovery keys are never compared with ordinary equality in public API |
| Rollback | Envelope rollback to an older valid revision is not detected in this release (technical-spec.md 15, 4.2); the revision is authenticated but not compared to a stored maximum here |
| Feature gates | No `test-util` feature exists in this crate; deterministic tests construct keys and nonces directly and use injected test RNGs from test code |

---

## 10. External crates

| Crate | Role | Source |
| --- | --- | --- |
| argon2 | Argon2id v1.3 password derivation | technical-spec.md 3.3 |
| chacha20poly1305 | XChaCha20-Poly1305 AEAD, including the STREAM primitive this crate composes | technical-spec.md 3.3 |
| hkdf | HKDF-SHA256 label separation | technical-spec.md 3.3 |
| sha2 | SHA-256 for HKDF | technical-spec.md 3.3 |
| blake3 | Recovery checksum and application hash | technical-spec.md 3.3 |
| zstd | Compression of vault objects before encryption | technical-spec.md 3.3 |
| ciborium | CBOR encode/decode of key lists and the credential-store blob | technical-spec.md 3.3 |
| serde | Derives for the CBOR schema | technical-spec.md 3.3 |
| zeroize | Zeroizing secret types and temporary buffers | technical-spec.md 3.3 |
| thiserror | `crypto::Error` | technical-spec.md 3.3 |
| proptest | Dev-dependency for round-trip, tamper and geometry properties | technical-spec.md 3.3 |
| unifs-types, unifs-support | Workspace contracts (section 2.1) | technical-spec.md 3.1 |

No Crockford Base32 crate is added: the encoder and decoder are small, fixed, and covered by known-answer vectors, so the workspace gains no dependency. No constant-time comparison crate is added: the two-byte checksum comparison is a tiny fixed loop over public-length data. No `rand`, `getrandom`, `secrecy`, `hex`, `base64` or `md-5` dependency is added here; `md-5` belongs to the provider and storage checksum path, not to this crate. Any further dependency requires the AGENTS.md approval path.

---

## 11. Test plan

Ordered micro-features for TDD. Each starts with a failing test verified to fail for the intended reason, ends green, and then runs fmt, clippy, nextest, the dependency-rule script, and deny. Layers follow technical-spec.md 14.

| # | Name | Spec section | Layer | Key cases |
| --- | --- | --- | --- | --- |
| 1 | error_catalog_and_secret_types | 4.9, 7, 9 | unit | Every code's literal string and kind; no secret context; Display equals code; redacted Debug for keys and byte secrets; deterministic generation from an injected RNG; entropy failure mapping |
| 2 | recovery_key_text | 5.3 | known-answer, unit, property | Fixed payload to text golden; round trip; case, dashes, whitespace and O/I/L aliases; wrong length; invalid symbol; checksum typo; version byte; 32 random-byte inputs round trip |
| 3 | key_schedule | 4.1, 5.2, 5.3 | known-answer, unit | Pinned Argon2id vectors at two parameter sets; pinned lookup, copy and file-key vectors; label and salt separation; version as 4 big-endian bytes; bounds below and above rejected before derivation; policy from config |
| 4 | key_lists_and_blob | 4.4, 5.2 | unit, property | Envelope and blob round trip; canonical field order; count, version, key-length, duplicate, unknown-field and trailing-byte rejection; 4096-byte cap; redacted Debug; random valid versions round trip |
| 5 | envelope_seal_open | 4.2, 5.1, 5.2, 6.1 | known-answer, unit | Round trip; revision preserved; two-vault-key rotation envelope; wrong password; header view; golden envelope; policy refusal |
| 6 | envelope_bounds_and_tamper | 6.1 | unit | Truncation at every header and tag boundary; magic, version, KDF id; out-of-range parameters; body cap; flipped ciphertext, nonce, salt, revision and in-range parameter bytes |
| 7 | recovery_copy | 4.3, 5.4 | known-answer, unit | Golden copy; round trip; wrong recovery key; tampered header and body; truncation; oversized body; UNFR header |
| 8 | container_header_and_geometry | 4.5, 5.5, 6.3 | unit, property | 57-byte golden header; field round trip; every truncation; magic, version, content type, key version and segment-size bounds; binding verification; segment count, stored size, segment plaintext lengths, covering ranges, stored offsets and overflow |
| 9 | container_roundtrip | 4.5, 5.5 | known-answer, unit, property | Empty, one byte, smaller than a segment, exact multiple, multi-segment and random plaintexts; golden container; exact stored size; wrong key; random length and segment-size properties |
| 10 | container_tamper_and_partial_reads | 5.6, 6.2 | unit, property | Flip a ciphertext bit at every segment position; remove the final segment; truncate a tag; append bytes; swap segments; wrong flag; binding and segment-size changes; covering-segment-only reads; emitted and unauthenticated ranges; range bounds; random ranges match the plaintext slice |
| 11 | compression_and_hash | 4.6, 5.8, 5.9 | known-answer, unit, property | zstd round trip at levels 1, 3 and 22; level bounds; corrupt and truncated streams; output bound; BLAKE3 empty and `abc` vectors; incremental equals one-shot and is order-sensitive |
| 12 | key_operation_journals | 6.4, 6.5, 6.6 | unit | Password happy path and conflict retry; rotation every step and resume; skip and repeat rejected; recovery five-distinct-ID rule; unchanged-envelope path; rollback before confirmation; forward-only after; crash decision at every state; lookup IDs never keys |
| 13 | secret_hygiene_and_robustness | 4.2, 4.3, 4.5, 9 | security, property | Debug of every secret type contains no key bytes or recovery text; errors echo no input; arbitrary byte strings never panic the envelope header, container, recovery copy or recovery text decoders |

Coverage: 100% line coverage on the key schedule and journal transitions; at least 90% line coverage on envelope and container header validation, recovery decoding and container geometry; at least 85% line coverage for the crate overall (technical-spec.md 14).

---

## 12. Fixtures

| Asset | Location | Purpose |
| --- | --- | --- |
| recovery_key.txt | crates/unifs-crypto/tests/fixtures/ | Seed hex, payload hex and encoded text for known-answer recovery tests |
| key_schedule.txt | crates/unifs-crypto/tests/fixtures/ | Fixed inputs and expected hex for lookup, copy key, file keys and envelope key |
| argon2_vectors.txt | crates/unifs-crypto/tests/fixtures/ | RFC 9106 Argon2id vector and the in-range no-secret CLI vector |
| envelope_golden.hex | crates/unifs-crypto/tests/fixtures/ | Complete sealed envelope for fixed password, revision, salt, nonce and keys |
| recovery_copy_golden.hex | crates/unifs-crypto/tests/fixtures/ | Complete sealed recovery copy for fixed keys and nonce |
| container_golden.hex | crates/unifs-crypto/tests/fixtures/ | Complete container for fixed key, header and plaintext, with the plaintext hex alongside |
| container_header_golden.hex | crates/unifs-crypto/tests/fixtures/ | The 57-byte header alone |
| blake3_vectors.txt | crates/unifs-crypto/tests/fixtures/ | BLAKE3 empty and `abc` digests |

Goldens are regenerated only by an explicit format change accepted in the spec; a mismatch is a test failure, never an update. Fixture secrets are test-only fixed values and are named as such.

---

## 13. Done criteria

- Every operation in section 4 is implemented and reachable from the crate root or documented public modules.
- All 13 micro-features in section 11 were written red first and now pass; no test was weakened, skipped or deleted.
- `cargo fmt --all`, `cargo clippy -p unifs-crypto --all-targets -- -D warnings`, `cargo nextest run -p unifs-crypto --all-targets`, the dependency-rule script, and `cargo deny check` pass.
- No comments, rustdoc, or spec citations exist in code, fixtures or scripts; no `unsafe`; no `unwrap`, `expect` or `panic` outside tests.
- No I/O, OS clock, OS CSPRNG or runtime type appears in the crate; randomness is injected.
- Secret material is zeroized on drop, `Debug` is redacted, and no error or fixture leaks a secret through Display.
- Dependency manifest matches section 10 exactly.
- Formats, bounds, labels and state transitions match blueprint.md and technical-spec.md without a silent divergence.

---

## 14. Decision log

| Topic | Decision | Source |
| --- | --- | --- |
| Crate scope | Key schedule, envelope, recovery keys and copies, container, hashing, compression, secrets, key journals | technical-spec.md 3.1, 7 |
| Workspace dependencies | `unifs-types` and `unifs-support` only | technical-spec.md 3.1 |
| Envelope key composition | Argon2id output 32 bytes, then HKDF-SHA256 with `unifs/envelope/v1` and empty salt | technical-spec.md 7.2, refined here |
| HKDF empty salt | All-zero salt of hash length, per RFC 5869 | RFC 5869; refined here |
| Per-file info | ASCII `unifs/file/v1` followed by version as 4 big-endian bytes | technical-spec.md 7.2, refined here |
| CBOR schema | Map with `vault_keys`, `file_keys`; entries `version`, `key`; exact field order; unknown fields rejected | technical-spec.md 7.3, 8.2 conventions |
| Body cap | 4096 bytes including tag for envelope and recovery copy bodies; 4096 for the key blob | bound chosen here for safe allocation |
| Envelope AAD | Complete 67-byte header including nonce | technical-spec.md 7.3 |
| Recovery checksum order | Hash output bytes first two, appended without reversal | technical-spec.md 7.4, refined here |
| Recovery text | 56 symbols, 14 groups of 4, Crockford alphabet with alias tolerance | technical-spec.md 7.4 |
| Recovery copy header | `UNFR`, u16 version, 24-byte nonce; AAD is the 30-byte header | technical-spec.md 7.4, refined here |
| Container STREAM nonce | 19-byte prefix, 4-byte big-endian counter, 1-byte last flag | technical-spec.md 7.1, 7.5, refined here |
| Container empty plaintext | One empty final segment | technical-spec.md 7.5 |
| Container read strictness | Full segments until the final one; final length 16 to segment size plus 16; trailing bytes rejected | technical-spec.md 7.5, refined here |
| Binding enforcement | AAD authenticates the header; `verify_binding` compares caller expectations | technical-spec.md 7.5 |
| Partial reads | Covering segments only; final flag verified when covered | technical-spec.md 7.5, 10.3 |
| Compression | zstd before encryption for vault objects; caller-supplied decompression bound; never for file contents | technical-spec.md 7.5 |
| Hashing | BLAKE3 over stored bytes, incremental and one-shot | technical-spec.md 7.6 |
| Secret types | Zeroizing, redacted Debug, no public Clone for key lists | technical-spec.md 4.4, 7.7 |
| Recovery key errors | UserActionRequired because the key is local user input | technical-spec.md 4.3, refined here |
| Container and envelope errors | Integrity because objects come from untrusted storage | technical-spec.md 4.3, 14 |
| Journal semantics | Password change retries conflicts; rotation strictly forward; recovery replacement rolls back before user confirmation and rolls forward after | technical-spec.md 7.8, blueprint.md 4.7, 4.8 |
| Journal contents | Lookup IDs and state only, never keys or recovery keys | technical-spec.md 7.8 |
| Argon2 bounds source | `unifs-support::argon2_bounds` from `AppConfig` | technical-spec.md 4.5, 12.4 |
| Segment size bound | 1 to 16777216 bytes, matching the types storage-config rule | specs/unifs-types.md 5.4 |
| Crockford implementation | In-crate encoder and decoder; no new dependency | AGENTS.md dependency rule |
| Body limits and unknown fields | Reject oversize, trailing bytes and unknown fields at format version 1 | refined here for deterministic untrusted parsing |
| Test RNG | Injected deterministic RNG in test code only; crate has no test-util feature | technical-spec.md 4.1 |
| Fuzz targets | Envelope-header, container-header and recovery-key-text fuzzing live in the repo `fuzz` crate through `cargo-fuzz`; the `libfuzzer-sys` runtime is the tool dependency approved under the testing row | technical-spec.md 3.3, 14 |
| Micro-feature count | 13 ordered steps from error catalog through secret hygiene | section 11 |

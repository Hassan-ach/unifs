# crypto

## Purpose

`crypto` owns the cryptographic formats of Unifs: the key schedule, the sealed Key Envelope, versioned key blobs, recovery keys and recovery copies, the XChaCha20-Poly1305 segmented container, zstd compression for vault objects, hashing helpers, and the pure state machines for password change, key rotation, and recovery replacement. It does not perform I/O, talk to providers or the database, read configuration files, or decide when a key rotates. It takes an injected `support::Rng` and returns bytes, keys, and effects.

```mermaid
flowchart TD
    C["crypto"] --> F["formats: envelope, container, recovery copy"]
    C --> K["key schedule: Argon2id + HKDF labels"]
    C --> J["pure journals: password change, rotation, recovery"]
    C --> H["hashing + zstd"]
    C -.->|"not here"| X["I/O, providers, database, config"]
    R["support::Rng injected"] --> K
    J --> E["effects returned to the caller"]
```

## Position in the workspace

`crypto` depends on [`types`](types.md) for ids and error kinds, on [`support`](support.md) for `Rng`, `AppConfig`, `BoundedU32` and `ErrorKindOf`, and on the third-party crates `argon2`, `chacha20poly1305`, `hkdf`, `sha2`, `blake3`, `zstd` and `ciborium`. It has no other workspace dependency.

Four crates depend on it:

| Crate | Use |
| --- | --- |
| [`vault`](vault.md) | Compresses and encrypts snapshot and change-record objects, and reads them back. |
| [`storage`](storage.md) | Streams containers during upload and download, and hashes stored bytes with BLAKE3. |
| [`provider-local`](provider-local.md) | Decodes container headers and computes stored ranges when serving local objects. |
| [`app`](app.md) | Seals and opens envelopes, creates recovery keys and copies, derives File Keys, and drives the recovery-replacement journal. |

The crate is an engine crate. `scripts/check-dependency-rules.sh` forbids it from depending on [`provider-gdrive`](provider-gdrive.md) or `provider-local`. The direction is one way: `crypto` knows nothing about vaults, providers, or storage layout.

```mermaid
flowchart LR
    C["crypto"]
    C --> V["vault: snapshot and change-record objects"]
    C --> S["storage: container streaming, BLAKE3"]
    C --> L["provider-local: container header, stored ranges"]
    C --> A["app: envelopes, recovery, File Keys, journal"]
```

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    support --> crypto
    types --> crypto
    crypto --> app
    crypto --> provider_local
    crypto --> storage
    crypto --> vault
    app["app"]
    crypto["crypto"]
    provider_local["provider-local"]
    storage["storage"]
    support["support"]
    types["types"]
    vault["vault"]
```

## Main types and traits

| Name | Rustdoc | Role |
| --- | --- | --- |
| `SecretKey` | [link](../api/crypto/struct.SecretKey.html) | A 32-byte symmetric key. Zeroizes on drop, compares in constant time with `ct_eq`, and redacts its `Debug`. |
| `SecretBytes` | [link](../api/crypto/struct.SecretBytes.html) | An owned byte buffer that zeroizes on drop and redacts its `Debug`; used for the CBOR key blob. |
| `Argon2Policy` | [link](../api/crypto/struct.Argon2Policy.html) | The memory, iteration, and parallelism triple for Argon2id. Can be built from `AppConfig` or read from an envelope header. |
| `Argon2Limits` | [link](../api/crypto/struct.Argon2Limits.html) | The allowed bounds for a policy, taken from `support::argon2_bounds`. |
| `EnvelopeHeader` | [link](../api/crypto/struct.EnvelopeHeader.html) | The parsed 67-byte public envelope header: revision, Argon2 policy, salt, and nonce. |
| `OpenedEnvelope` | [link](../api/crypto/struct.OpenedEnvelope.html) | The revision and the `EnvelopeKeys` returned after a successful open. |
| `EnvelopeKeys` | [link](../api/crypto/struct.EnvelopeKeys.html) | One or two Vault Keys and exactly one File Key, each with a version. |
| `VersionedKey` | [link](../api/crypto/struct.VersionedKey.html) | A `KeyVersion` paired with a `SecretKey`. |
| `KeyPurpose` | [link](../api/crypto/enum.KeyPurpose.html) | Selects the Vault or File key list in `EnvelopeKeys::key_for_version`. |
| `RecoveryKey` | [link](../api/crypto/struct.RecoveryKey.html) | A 35-byte payload with version, secret, and checksum, plus its Crockford Base32 text form. |
| `ContainerHeader` | [link](../api/crypto/struct.ContainerHeader.html) | The 57-byte header of a segmented container: content type, key version, segment size, binding, nonce prefix. |
| `ContainerContentType` | [link](../api/crypto/enum.ContainerContentType.html) | `File`, `Snapshot`, or `ChangeRecord`. |
| `ContainerEncoder` | [link](../api/crypto/struct.ContainerEncoder.html) | Incremental container encryption: `push` bytes, then `finish`. |
| `ContainerDecoder` | [link](../api/crypto/struct.ContainerDecoder.html) | Incremental container decryption: `push` stored bytes, then `finish`. |
| `StoredBytesHasher` | [link](../api/crypto/struct.StoredBytesHasher.html) | Incremental BLAKE3 hasher over stored bytes. |
| `PasswordChangeJournal` | [link](../api/crypto/struct.PasswordChangeJournal.html) | Password-change state machine over `PasswordChangeState`, `PasswordChangeEvent` and `PasswordChangeEffect`. |
| `RotationJournal` | [link](../api/crypto/struct.RotationJournal.html) | Vault Key rotation state machine over `RotationState`, the six `RotationEvent` values and `RotationEffect`. |
| `RecoveryReplacementJournal` | [link](../api/crypto/struct.RecoveryReplacementJournal.html) | Recovery-set replacement state machine over `RecoveryReplacementState`, `RecoveryReplacementEvent` and `RecoveryReplacementEffect`; `after_crash` returns a `RecoveryCrashDecision`. |
| `Error` | [link](../api/crypto/enum.Error.html) | The crate error type: a stable code string and an `ErrorKind`. |
| `seal_envelope`, `open_envelope`, `open_envelope_header` | [link](../api/crypto/fn.seal_envelope.html), [link](../api/crypto/fn.open_envelope.html), [link](../api/crypto/fn.open_envelope_header.html) | Create, open, or inspect a Key Envelope. |
| `derive_envelope_key`, `derive_file_key`, `derive_recovery_lookup`, `derive_recovery_copy_key`, `validate_argon2_policy` | [link](../api/crypto/fn.derive_envelope_key.html), [link](../api/crypto/fn.derive_file_key.html), [link](../api/crypto/fn.derive_recovery_lookup.html), [link](../api/crypto/fn.derive_recovery_copy_key.html), [link](../api/crypto/fn.validate_argon2_policy.html) | The key schedule. |
| `encode_keys_blob`, `decode_keys_blob` | [link](../api/crypto/fn.encode_keys_blob.html), [link](../api/crypto/fn.decode_keys_blob.html) | Convert `EnvelopeKeys` to and from the CBOR blob kept in the credential store. |
| `seal_recovery_copy`, `open_recovery_copy` | [link](../api/crypto/fn.seal_recovery_copy.html), [link](../api/crypto/fn.open_recovery_copy.html) | Encrypt and decrypt a recovery copy of the key lists. |
| `encrypt_container`, `decrypt_container`, `decrypt_segment` | [link](../api/crypto/fn.encrypt_container.html), [link](../api/crypto/fn.decrypt_container.html), [link](../api/crypto/fn.decrypt_segment.html) | Whole-buffer container encryption, whole-buffer decryption, and one-segment decryption. |
| `read_plaintext_range`, `read_plaintext_range_stored` | [link](../api/crypto/fn.read_plaintext_range.html), [link](../api/crypto/fn.read_plaintext_range_stored.html) | Read a plaintext range by decrypting only the covering segments. |
| `segment_count`, `container_stored_size`, `segment_plaintext_len`, `segments_covering`, `stored_range_for_segments` | [link](../api/crypto/fn.segment_count.html), [link](../api/crypto/fn.container_stored_size.html), [link](../api/crypto/fn.segment_plaintext_len.html), [link](../api/crypto/fn.segments_covering.html), [link](../api/crypto/fn.stored_range_for_segments.html) | Pure container geometry used for sizing and range reads. |
| `compress_vault_object`, `decompress_vault_object` | [link](../api/crypto/fn.compress_vault_object.html), [link](../api/crypto/fn.decompress_vault_object.html) | zstd compression and bounded decompression for vault objects. |
| `hash_stored_bytes` | [link](../api/crypto/fn.hash_stored_bytes.html) | One-shot BLAKE3 hash of stored bytes. |
| `recovery_checksum` | [link](../api/crypto/fn.recovery_checksum.html) | The two-byte BLAKE3 checksum prefix used by `RecoveryKey`. |

The crate defines no traits of its own.

```mermaid
classDiagram
    class SecretKey
    class VersionedKey {
        +KeyVersion
        +SecretKey
    }
    class EnvelopeKeys {
        +1 to 2 Vault Keys
        +exactly 1 File Key
    }
    class OpenedEnvelope {
        +revision
        +keys
    }
    class EnvelopeHeader {
        +revision
        +policy
        +salt
        +nonce
    }
    class ContainerHeader {
        +content_type
        +key_version
        +segment_size
        +binding
        +nonce_prefix
    }
    class RecoveryKey {
        +version
        +secret
        +checksum
    }
    class Error {
        +code
        +kind
    }
    EnvelopeKeys *-- VersionedKey
    VersionedKey *-- SecretKey
    OpenedEnvelope *-- EnvelopeKeys
```

## How it works

### Key Envelope

1. The caller builds `Argon2Policy` from `AppConfig` and `Argon2Limits` from `support::argon2_bounds`.
2. `seal_envelope` validates the policy against the limits, draws a 16-byte salt and a 24-byte nonce from the injected RNG, and encodes the 67-byte header.
3. It derives the envelope key with Argon2id (version `0x13`, 32-byte tag) and re-derives it through HKDF-SHA256 with the label `unifs/envelope/v1`.
4. It CBOR-encodes the key lists, seals them with XChaCha20-Poly1305 using the header as associated data, and returns `header || ciphertext`.
5. `open_envelope` parses the header with `open_envelope_header`, checks the body length, derives the key, opens the body, and decodes the lists into `EnvelopeKeys`.
6. The header is associated data, so its revision, Argon2 parameters, salt, and nonce are authenticated by the tag. The sealed envelope is a `Vec<u8>`; there is no `KeyEnvelope` type.

The diagram shows the envelope key schedule, the internal `derive_envelope_key` calls in `seal_envelope` and `open_envelope`, and the Vault Keys and File Key obtained from `EnvelopeKeys`.

```mermaid
flowchart TD
    PW["password"] --> DEK["derive_envelope_key<br/>Argon2id + HKDF-SHA256"]
    PARAMS["salt, Argon2Policy,<br/>Argon2Limits"] --> DEK
    DEK --> EK["envelope key<br/>(SecretKey)"]
    SEAL["seal_envelope"] -.->|calls| DEK
    OPEN["open_envelope"] -.->|calls| DEK
    SEAL --> ENV["Key Envelope"]
    ENV --> OPEN
    OPEN --> OPENED["OpenedEnvelope"]
    OPENED -->|into_keys| KEYS["EnvelopeKeys"]
    KEYS --> VK["Vault Keys"]
    KEYS --> FK["File Key"]
    FK --> DFK["derive_file_key"]
```

The other derivations use separate HKDF labels:

| Function | Input | Output |
| --- | --- | --- |
| `derive_envelope_key` | password, 16-byte salt, policy | 32-byte envelope key |
| `derive_recovery_lookup` | recovery secret, no salt | 16-byte `LookupId` |
| `derive_recovery_copy_key` | recovery secret | 32-byte copy key |
| `derive_file_key` | File Key, `FileId`, `KeyVersion` | 32-byte File Key for that file and version |

`derive_file_key` uses the `FileId` wire bytes as the HKDF salt and `unifs/file/v1 || version` as the info, and rejects version zero. The full hierarchy is described in [Key hierarchy](../concepts/key-hierarchy.md).

### Segmented container

1. `ContainerHeader::new` validates `segment_size` in `1..=16_777_216`, rejects key version zero, and draws a 19-byte nonce prefix.
2. `ContainerHeader::encode` writes 57 bytes: magic `UNFC`, version, content type, key version, segment size, `BindingId`, binding number, and nonce prefix.
3. `encrypt_container` computes the segment count and stored size, writes the header, then seals each plaintext chunk.
4. Each segment nonce is `prefix(19) || segment_index(u32, big-endian) || is_last(u8)`. The header is associated data for every segment.
5. `decrypt_container` walks the body at the fixed stride `segment_size + 16`. Every segment before the last is exactly that stride; the last segment is whatever remains, up to one stride.
6. Streaming uses the same format. `ContainerEncoder::push` emits a segment once more than one segment is buffered and writes the header on the first output; `finish` seals the final segment with the last flag. `ContainerDecoder` is the mirror image and requires a final segment at `finish`.
7. Range reads use `segments_covering` to find the first and last segment, `stored_range_for_segments` to find their stored bytes, and `decrypt_segment` on each covering segment only. [File encryption](../concepts/file-encryption.md) describes how files use this container.

### Recovery key and recovery copy

1. `RecoveryKey` holds a 35-byte payload: one version byte, the 32-byte secret, and a two-byte BLAKE3 checksum over the first 33 bytes.
2. `RecoveryKey::encode` writes 56 symbols from the Crockford Base32 alphabet `0123456789ABCDEFGHJKMNPQRSTVWXYZ`, with a dash every four symbols, for 69 characters.
3. `RecoveryKey::parse` ignores case, dashes, and whitespace, maps `O` to `0` and `I`/`L` to `1`, then checks length, alphabet, version, and checksum.
4. `seal_recovery_copy` encrypts the same key lists under `derive_recovery_copy_key(recovery)` into a `UNFR` object: a 30-byte header with magic, version, and nonce, then the AEAD body.
5. `open_recovery_copy` validates the header and opens the body with the recovery key. The recovery set and its lifecycle are described in [Recovery keys](../concepts/recovery-keys.md).

### Vault object compression and hashing

`compress_vault_object` accepts zstd levels `1..=22`. `decompress_vault_object` reads at most `max_len + 1` bytes so an oversized stream is reported as `CompressionBound`. `hash_stored_bytes` and `StoredBytesHasher` compute BLAKE3 over the bytes as stored, which means ciphertext, not plaintext.

### Journals

Each journal is a pure state machine.

1. `start` returns the initial state and the first effect.
2. `apply(event)` either returns the next effect and advances the state, or returns `JournalInvalidTransition`.
3. `resume` returns the effect for the current state after a restart.
4. `RecoveryReplacementJournal::after_crash` returns a `RecoveryCrashDecision`: roll back, resume an effect, or report completion.

The crate only returns effects such as `UploadDualKeyEnvelope` or `DeleteOldCopies`. The caller performs the I/O and persists the state. How the app persists and resumes these effects is described in [Operation journals](../concepts/operation-journals.md).

## Key design decisions

- Injected RNG instead of ambient entropy: every salt, nonce, and key can be reproduced in tests with `FixedSeedRng`, and entropy failure is explicit.
- Argon2id followed by HKDF with the `unifs/envelope/v1` label: the expensive KDF produces one 32-byte tag, and HKDF binds it to the envelope purpose.
- Per-purpose HKDF labels (`unifs/envelope/v1`, `unifs/file/v1`, `unifs/recovery/lookup/v1`, `unifs/recovery/enc/v1`): a key derived for one purpose cannot be reused for another, and lookup ids can be published without exposing the copy key.
- The envelope header is associated data: revision, policy, salt, and nonce are authenticated without a second tag.
- The key blob allows one or two Vault Keys but exactly one File Key: a rotation envelope can carry both the old and the new Vault Key in one object.
- The key blob uses `serde(deny_unknown_fields)` and rejects trailing bytes: a malformed or extended blob is an error, not silently accepted.
- The container stores no plaintext length: decryption infers the final segment from the remaining bytes, and the caller supplies the expected length for range reads.
- The last-segment flag is inside the nonce: removing, appending, or swapping segments changes the nonce and fails authentication.
- The recovery checksum is only two bytes: it catches typing errors, while the AEAD on the recovery copy provides tamper detection.
- Journals return effects and hold no I/O: the state machine is testable without a database or network, and the caller owns persistence.
- Secret types zeroize on drop, redact `Debug`, and compare in constant time: secrets do not leak through logs or timing.

```mermaid
flowchart LR
    P["password"] --> A["Argon2id"]
    A --> H["HKDF-SHA256"]
    H -->|"unifs/envelope/v1"| E["envelope key"]
    H -->|"unifs/file/v1"| F["File Key"]
    H -->|"unifs/recovery/lookup/v1"| L["LookupId"]
    H -->|"unifs/recovery/enc/v1"| R["recovery copy key"]
```

## Errors

`crypto::Error` has 27 variants. Every variant carries a stable code string and maps to a `types::ErrorKind`.

| Family | Variants | Kind |
| --- | --- | --- |
| Envelope and container integrity | `Magic`, `FormatVersion`, `Truncated`, `KdfId`, `KdfBounds`, `BodyTooLarge`, `Aead`, `Cbor`, `EnvelopeShape`, `KeyVersion`, `ContentType`, `SegmentSize`, `SegmentLength`, `SegmentOrder`, `Binding`, `Compression`, `CompressionBound` | `Integrity` |
| Recovery input | `RecoveryInvalidLength`, `RecoveryInvalidChar`, `RecoveryChecksum`, `RecoveryVersion` | `UserActionRequired` |
| Programming or environment faults | `ContainerTooLarge`, `CompressionLevel`, `JournalInvalidTransition`, `JournalRecoverySetShape`, `Derivation`, `EntropyUnavailable` | `Bug` |

Causes are malformed or truncated objects, failed authentication, invalid recovery text, impossible journal transitions, and entropy failure. `Aead` covers both a wrong password and a tampered ciphertext; the crate cannot tell them apart. Errors carry no context, no password, and no key material in `Display` or `Debug`.

Callers handle errors in three ways:

- `app` maps `Error::Aead` from an unlock attempt to `AppError::InvalidPassword` and wraps the rest as `AppError::Crypto`.
- `vault` and `storage` convert `crypto::Error` into their own error type while preserving the code and kind.
- Any `support::Error` becomes `crypto::Error::EntropyUnavailable` through `From`, because the crate only receives support errors from the RNG.

`crates/crypto/tests/error_catalog.rs` pins every code and kind.

```mermaid
flowchart TD
    E["crypto::Error: 27 variants"] --> I["Integrity"]
    E --> U["UserActionRequired"]
    E --> B["Bug"]
    I --> I1["envelope, container, compression failures"]
    U --> U1["recovery text input"]
    B --> B1["size, level, journal, derivation, entropy faults"]
    I --> H["app: Aead -> InvalidPassword, rest -> Crypto"]
    U --> H
    B --> H
```

## Configuration and features

The crate defines no Cargo features. `support` is a normal dependency and is repeated as a dev-dependency with the `test-util` feature for `FixedSeedRng` and `FailingRng`.

Configuration reaches the crate through `support::AppConfig`; `crypto` never reads a file.

| Key | Default | Bounds | Used by |
| --- | --- | --- | --- |
| `argon2.memory_kib` | `65536` | `19456..=524288` | `Argon2Policy::from_config` |
| `argon2.iterations` | `3` | `2..=10` | `Argon2Policy::from_config` |
| `argon2.parallelism` | `4` | `1..=16` | `Argon2Policy::from_config` |
| `container.segment_size` | `1048576` | `1..=16777216` | Callers of `ContainerHeader::new`; crypto validates the range. |
| `compression.zstd_level` | `3` | `1..=22` | Callers of `compress_vault_object`; crypto validates the level. |

Tunable constants:

| Constant | Value | Meaning |
| --- | --- | --- |
| `ENVELOPE_HEADER_LEN` | 67 | Envelope header size in bytes. |
| `ENVELOPE_SALT_LEN` | 16 | Argon2 salt size. |
| `ENVELOPE_NONCE_LEN` | 24 | XChaCha20 nonce size. |
| `MAX_ENVELOPE_BODY_BYTES` | 4096 | Ciphertext cap checked on open. |
| `CONTAINER_HEADER_LEN` | 57 | Container header size in bytes. |
| `CONTAINER_NONCE_PREFIX_LEN` | 19 | Random prefix of every segment nonce. |
| `MIN_SEGMENT_SIZE_BYTES` / `MAX_SEGMENT_SIZE_BYTES` | 1 / 16777216 | Accepted segment sizes. |
| `MAX_KEY_BODY_BYTES` | 4096 | CBOR key-blob cap. |
| `RECOVERY_PAYLOAD_LEN` / `RECOVERY_SYMBOL_COUNT` / `RECOVERY_TEXT_LEN` | 35 / 56 / 69 | Recovery key sizes. |
| `RECOVERY_COPY_HEADER_LEN` | 30 | Recovery copy header size. |
| `MAX_RECOVERY_COPY_BODY_BYTES` | 4096 | Recovery copy ciphertext cap. |

`RECOVERY_SET_SIZE` is a private constant of value 5 in `crates/crypto/src/journal.rs`. All configuration keys are listed in [Configuration](../concepts/configuration.md).

```mermaid
flowchart LR
    A["AppConfig"] --> A1["argon2.memory_kib / iterations / parallelism"]
    A --> A2["container.segment_size"]
    A --> A3["compression.zstd_level"]
    A1 --> P["Argon2Policy::from_config"]
    A2 --> H["ContainerHeader::new"]
    A3 --> C["compress_vault_object"]
    T["dev-dependency support with test-util"] --> R["FixedSeedRng / FailingRng"]
```

## Testing

The crate is tested through integration tests in `crates/crypto/tests`, plus unit tests in `crates/crypto/src/keys/unit_tests.rs` for the private CBOR wire shape.

| Test file | What it covers |
| --- | --- |
| `envelope.rs` | Round trip, two-key rotation envelope, wrong password, truncation at each boundary, magic/version/KDF checks, policy bounds, body cap, tampering, golden envelope. |
| `key_schedule.rs` | Pinned Argon2id and HKDF vectors, independent derivations, zero version rejection, config defaults and bounds. |
| `keys_blob.rs` | Blob round trip, deterministic encoding, oversized blob, missing version, shape rules, redacted debug. |
| `recovery_key_text.rs` | Text round trip, case/dash/whitespace handling, aliases, length and alphabet errors, checksum typo, version, deterministic generation, redaction, known-answer vector. |
| `recovery_copy.rs` | Round trip, `UNFR` header, wrong recovery key, truncation, bad magic/version, tampering, body cap, golden copy. |
| `container_header.rs` | Fixed 57-byte layout, round trip, trailing object bytes accepted, content types, truncation, field validation, segment bounds, binding checks, nonce prefix, golden header. |
| `container_geometry.rs` | Segment count, stored size, final segment length, covering segments, stored ranges, overflow rejection. |
| `container_roundtrip.rs` | Empty and boundary plaintexts, field preservation, wrong key, exact stored sizes, golden container. |
| `container_stream.rs` | Streaming equals whole-buffer output, arbitrary chunk splits, header exposure, tampered segment, truncated stream, finished encoder/decoder. |
| `container_tamper.rs` | Per-segment authentication, removed final segment, truncated tag, appended bytes, swapped segments, last-flag tampering, binding changes, range reads. |
| `compression_hash.rs` | BLAKE3 known-answer vectors, incremental hashing, zstd boundaries, level validation, decompression bound, corrupt stream. |
| `journal.rs` | Every transition, invalid transitions, resume effects, crash decisions, five distinct lookup ids. |
| `error_catalog.rs` | Every error code, kind, uniqueness, and absence of context. |
| `secret_types.rs`, `secret_hygiene.rs` | Deterministic generation, entropy failure, debug redaction, no secret text in errors. |
| `property.rs` | `proptest`: container round trips, bit-flip detection, geometry invariants, partial reads, recovery round trip, arbitrary bytes never panic, key list round trip, hash equivalence. |

Golden values live in `crates/crypto/tests/fixtures`: `envelope_golden.hex`, `container_golden.hex`, `container_header_golden.hex`, `recovery_copy_golden.hex`, `key_schedule.txt`, `recovery_key.txt`, and `blake3_vectors.txt`. `tests/fixtures/mod.rs` provides `value`, `hex`, `hex32`, and `hex16`.

The only test doubles are RNG ports: `support::test_util::FixedSeedRng` for deterministic bytes and `FailingRng` for entropy errors. The crate has no filesystem, network, or clock port to mock; tests read golden files directly from `tests/fixtures`.

Run the crate tests with:

```sh
cargo nextest run -p crypto
```

A single test file can be selected with `cargo nextest run -p crypto --test container_tamper`.

```mermaid
flowchart LR
    T["crates/crypto/tests + keys unit tests"]
    T --> E["envelope, key_schedule, keys_blob"]
    T --> R["recovery_key_text, recovery_copy"]
    T --> C["container header, geometry, roundtrip, stream, tamper"]
    T --> J["journal, error_catalog, secret types and hygiene"]
    T --> P["property.rs: proptest"]
    F["golden fixtures"] --> E
    F --> R
    F --> C
    D["test doubles: FixedSeedRng, FailingRng"] --> T
```

## Gotchas

- The container header has no plaintext length. `decrypt_container` infers the final segment, but `read_plaintext_range` needs the exact plaintext length from the caller; a wrong length fails the stored-size check with `SegmentOrder`.
- `read_plaintext_range_stored` does not decode or compare a header. The caller must pass a header that matches the stored slice and the correct `stored_start` offset. Use `read_plaintext_range` when the whole object is available.
- The envelope header is parsed before authentication. `open_envelope_header` does not validate Argon2 bounds; `derive_envelope_key` does. Always pass real `Argon2Limits`, or a hostile envelope can choose a cost inside a wide-open range.
- `open_envelope` checks magic, version, KDF id, and body size before running Argon2. The cap applies to the ciphertext on open, so a CBOR body larger than 4080 bytes cannot round-trip. Valid key lists are far smaller.
- Empty plaintext still produces one segment and one 16-byte tag. With a 57-byte header, the stored size is 73 bytes.
- The final segment may be exactly `segment_size`. Appending a segment or removing the final one changes the last flag or the segment index in the nonce, so both fail authentication.
- `ContainerEncoder::push` does not emit a segment while the pending buffer is exactly one segment long. That segment is sealed by `finish` with the last flag, so output lags by up to one segment.
- `RecoveryReplacementJournal` accepts `UserConfirmed` from both `NewCopiesUploaded` and `EnvelopeUploaded`, and rejects `Abort` after confirmation. Rollback is only possible before the user confirms.
- `EnvelopeKeys` rejects zero and duplicate versions, but it does not require versions to be ordered. Callers select a key with `key_for_version`.
- `open_envelope` returns the authenticated revision from the header. It does not compare that revision with the caller's current session revision.
- `ContainerHeader::verify_binding` compares content type, binding id, and binding number only. It does not compare key version, segment size, or nonce prefix.
- `RecoveryReplacementJournal::start` rejects any set other than exactly five distinct `LookupId` values.
- `RotationJournal` and `PasswordChangeJournal` are exported and tested, but no crate outside `crypto` uses them yet. `app` persists its own step strings through the database journal (`crates/app/src/vault_rotation/rotate.rs`, `crates/app/src/vault_recovery/password.rs`); only `RecoveryReplacementJournal` is consumed by `app` (`crates/app/src/vault_recovery/keys.rs`).

```mermaid
flowchart LR
    A["container header stores no plaintext length"] --> A1["read_plaintext_range needs the exact length or SegmentOrder"]
    B["header is parsed before authentication"] --> B1["pass real Argon2Limits"]
    C["push keeps exactly one segment buffered"] --> C1["output lags by one segment; finish seals it"]
    D["final segment may equal segment_size"] --> D1["append or remove the final segment and auth fails"]
    E["verify_binding ignores nonce prefix"] --> E1["the caller must compare it"]
```

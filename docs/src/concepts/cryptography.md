# Cryptography

## What it is

`crypto` is the workspace crate that owns the stored formats of Unifs: the key schedule, the sealed Key Envelope, the segmented container, recovery keys and recovery copies, BLAKE3 hashing, and zstd compression for vault objects. It takes a password or key, bytes, and an injected RNG, and returns keys, bytes, or journal effects. It performs no I/O, reads no configuration file, and talks to no provider.

The Key Envelope is a sealed key blob. It is not a file container. Files and vault objects use the segmented container described in [File encryption](file-encryption.md).

```mermaid
flowchart LR
    IN["inputs<br/>password or key, bytes, RNG"] --> CR["crypto crate"]
    CR --> F1["key schedule"]
    CR --> F2["Key Envelope"]
    CR --> F3["segmented container"]
    CR --> F4["recovery keys and copies"]
    CR --> F5["BLAKE3 and zstd"]
    CR --> OUT["outputs<br/>keys, bytes, journal effects"]
    CR -. "no I/O, no config, no provider" .-> X["outside world"]
```

## Why the project uses it

Unifs keeps vault metadata and file bytes on providers it does not control. Every path that writes or reads those bytes must agree on how a password becomes a key, how a key list is sealed, and how a stored range is authenticated. Keeping those definitions in one crate means vault snapshots, change records, uploads, downloads, and recovery all use the same primitives.

The crate is also the place where formats are pinned. Golden files under `crates/crypto/tests/fixtures` fix the envelope layout, the container layout, the header layout, the recovery copy, the Argon2id vectors, and the HKDF vectors. A change that alters output bytes fails those tests before it reaches the app; see [Testing approach](testing.md).

```mermaid
flowchart TD
    A["vault snapshots"] --> D["one set of format definitions"]
    B["change records"] --> D
    C["uploads and downloads"] --> D
    E["recovery"] --> D
    F["golden fixtures"] -->|pin| D
    D --> G["a format change fails tests early"]
```

## How it works in Unifs

### Key schedule

The password is stretched with Argon2id, then split into keys by HKDF purpose labels.

```mermaid
flowchart LR
    P["password + 16-byte salt"] --> A["Argon2id<br/>32-byte tag"]
    A --> H["HKDF-SHA256<br/>unifs/envelope/v1"]
    H --> E["envelope key"]
    E --> O["open Key Envelope"]
    O --> V["Vault Keys"]
    O --> F["File Key"]
    R["recovery secret"] --> L["HKDF<br/>unifs/recovery/lookup/v1"]
    R --> C["HKDF<br/>unifs/recovery/enc/v1"]
    F --> K["HKDF salt = FileId<br/>info = unifs/file/v1 || version"]
    K --> PF["per-file key"]
```

| Derivation | Input key material | HKDF salt | HKDF info | Output |
| --- | --- | --- | --- | --- |
| Envelope key | Argon2id tag over the password | 32 zero bytes | `unifs/envelope/v1` | 32-byte key |
| Recovery lookup | 32-byte recovery secret | none (zero salt) | `unifs/recovery/lookup/v1` | 16-byte `LookupId` |
| Recovery copy key | 32-byte recovery secret | 32 zero bytes | `unifs/recovery/enc/v1` | 32-byte key |
| Per-file key | File Key | `FileId` wire bytes (16 bytes) | `unifs/file/v1` followed by the big-endian `KeyVersion` | 32-byte key |

The 16-byte salt belongs to Argon2id. The HKDF step that follows uses zero salt. The envelope key is the HKDF output, not the raw Argon2id tag.

Argon2id uses `Algorithm::Argon2id`, `Version::V0x13`, a 16-byte salt, and a 32-byte output. Its policy is the triple memory in KiB, iterations, and parallelism. The policy is checked against fixed bounds before any work: memory `19_456..=524_288` KiB, iterations `2..=10`, parallelism `1..=16`. A value outside those bounds returns `crypto.integrity.kdf_bounds`. The bounds come from `support::argon2_bounds`, which ignores the configuration argument; they are constants in the code, not tunable settings.

Every later derivation is HKDF-SHA256. A separate purpose label per output prevents one derived key from being reused for another purpose. The recovery lookup is 16 bytes; every other output is 32 bytes. `derive_file_key` rejects `KeyVersion(0)`. The same File Key, FileId, and version always produce the same per-file key.

### AEAD

The only AEAD is XChaCha20-Poly1305. It uses a 24-byte nonce and appends a 16-byte tag to the ciphertext. The associated data is always the header of the object being sealed: the 67-byte envelope header for an envelope body, the 57-byte container header for every segment, and the 30-byte recovery-copy header for a recovery copy.

```mermaid
flowchart LR
    EH["67-byte envelope header"] --> EB["sealed envelope body"]
    CH["57-byte container header"] --> CS["each sealed segment"]
    RH["30-byte recovery header"] --> RB["sealed recovery-copy body"]
```

`seal` and `open` are private to the crate. Callers use `seal_envelope`, `open_envelope`, `seal_recovery_copy`, `open_recovery_copy`, `encrypt_container`, `decrypt_container`, `decrypt_segment`, or the range-read functions.

### Key Envelope

The header is exactly 67 bytes:

| Offset | Size | Field | Value |
| --- | --- | --- | --- |
| 0 | 4 | magic | `UNFE` |
| 4 | 2 | format version | `1` |
| 6 | 8 | envelope revision | `u64`, big-endian |
| 14 | 1 | KDF id | `1` for Argon2id |
| 15 | 4 | Argon2 memory | KiB, big-endian |
| 19 | 4 | Argon2 iterations | big-endian |
| 23 | 4 | Argon2 parallelism | big-endian |
| 27 | 16 | salt | random |
| 43 | 24 | nonce | random |

The body is a CBOR key list, sealed with the envelope key, with the 67 header bytes as associated data. `MAX_ENVELOPE_BODY_BYTES` is 4096 and applies to the ciphertext including its 16-byte tag. `MAX_KEY_BODY_BYTES` is 4096 and applies to the encoded CBOR body.

`EnvelopeKeys` holds one or two `VersionedKey` values for the Vault and exactly one for the File. Every key is 32 bytes. Versions must be non-zero and unique within each list. The CBOR wire struct rejects unknown fields, rejects trailing bytes after the value, and rejects a body that is too large.

Sealing works in five steps:

1. Validate the Argon2 policy against the limits.
2. Draw a 16-byte salt and a 24-byte nonce from the injected RNG.
3. Encode the header and derive the envelope key from the password and salt.
4. CBOR-encode the key lists, then seal them with the header as associated data.
5. Return `header || ciphertext`.

Opening reverses the process. It parses the header, checks magic, format version, and KDF id, checks that the ciphertext is at least one tag and at most the body cap, derives the key using the policy from the header, opens the body, and decodes the key lists. The header is authenticated by the tag, so a changed revision, salt, or nonce, or a policy changed to another in-bounds value, fails with `crypto.integrity.aead`. An out-of-bounds policy fails earlier with `crypto.integrity.kdf_bounds`.

The returned revision is authenticated but not compared with the session revision. Choosing the newest genuine envelope is a sync decision; see [Key hierarchy](key-hierarchy.md).

### Recovery material

`RecoveryKey` holds a 35-byte payload: one version byte, a 32-byte secret, and a two-byte BLAKE3 checksum over the first 33 bytes. Its text form is 56 symbols from the Crockford Base32 alphabet `0123456789ABCDEFGHJKMNPQRSTVWXYZ`, with a dash every four symbols, for 69 characters. Parsing ignores case, dashes, and whitespace, maps `O` to `0`, and maps `I` and `L` to `1`.

```mermaid
flowchart LR
    P["payload 35 bytes<br/>version 1 + secret 32 + checksum 2"] --> B["Crockford Base32<br/>56 symbols"]
    B --> T["69 characters<br/>dash every 4 symbols"]
    T --> N["normalize<br/>case, dashes, whitespace, O/I/L"]
    N --> V["verify version and BLAKE3 checksum"]
```

`derive_recovery_lookup` produces the 16-byte `LookupId` that can be published. `derive_recovery_copy_key` produces a separate 32-byte key for a recovery copy. A recovery copy is a `UNFR` object: a 30-byte header with magic, format version, and a 24-byte nonce, then the sealed CBOR key list. The body cap is 4096 bytes.

### Segmented container

The container header is 57 bytes and holds the magic `UNFC`, the format version, the content type, the key version, the segment size, a 16-byte binding id, a `u64` binding number, and a 19-byte random nonce prefix. The full layout is in [File encryption](file-encryption.md).

For plaintext length `L` and segment size `S`, the stored size is `57 + L + 16 * count`, where `count` is `1` for an empty plaintext and `ceil(L / S)` otherwise. Each segment is sealed separately and carries its own 16-byte tag.

A segment nonce is 24 bytes: the 19-byte header prefix, the segment index as a big-endian `u32`, and one byte that is `1` for the final segment and `0` otherwise. The header is the associated data of every segment. Changing the header, the index, or the final flag breaks authentication.

Whole-buffer and streaming encryption produce identical bytes. Streaming keeps at most one full segment buffered before `finish`, so output lags by up to one segment.

### Hashing and compression

`hash_stored_bytes` and `StoredBytesHasher` compute BLAKE3 over the bytes as stored. For an encrypted object that means ciphertext, not plaintext. The digest is exactly 32 bytes and is carried in `types::AppHash`. BLAKE3 is used for object and part hashes, and the recovery-key checksum uses its first two bytes. Provider checksums are separate: storage computes MD5 for provider upload verification.

`compress_vault_object` accepts zstd levels `1..=22`. `decompress_vault_object` takes a caller-supplied maximum and reads at most `max + 1` bytes, so an oversized stream fails with `crypto.integrity.compression_bound` instead of growing without limit. Only vault objects are compressed. File contents are stored as container plaintext segments without a compression step.

### Configuration

The crate reads no configuration file. Callers pass values from `support::AppConfig`, which is loaded from `~/.config/unifs/config.toml` when present and falls back to defaults otherwise. The template is `config.toml.example`. All keys are described in [Configuration](configuration.md).

| Key | Default | Accepted range | Effect |
| --- | --- | --- | --- |
| `argon2.memory_kib` | `65_536` | `19_456..=524_288` | Argon2id memory in KiB, and the envelope policy written into the header. |
| `argon2.iterations` | `3` | `2..=10` | Argon2id passes. |
| `argon2.parallelism` | `4` | `1..=16` | Argon2id lanes. |
| `container.segment_size` | `1_048_576` | `1..=16_777_216` | Segment size for new containers. Existing headers keep the size they were written with. |
| `compression.zstd_level` | `3` | `1..=22` | zstd level for vault objects. |

The Argon2 bounds are not part of `AppConfig`. They are constants in `support::argon2_bounds`, so a configuration value outside them is rejected with a warning and the default is used.

## Where it lives in the code

| Path | Contents |
| --- | --- |
| `crates/crypto/src/key_schedule.rs` | `Argon2Policy`, `Argon2Limits`, and the four HKDF derivations. |
| `crates/crypto/src/aead.rs` | XChaCha20-Poly1305 seal and open. |
| `crates/crypto/src/envelope.rs` | 67-byte envelope header, sealing and opening. |
| `crates/crypto/src/keys.rs` | `EnvelopeKeys`, `VersionedKey`, CBOR key-list encoding, body caps. |
| `crates/crypto/src/recovery.rs` | `RecoveryKey`, payload, checksum, Crockford text encoding. |
| `crates/crypto/src/recovery_copy.rs` | `UNFR` recovery copy. |
| `crates/crypto/src/container/header.rs` | 57-byte container header, content type, binding check. |
| `crates/crypto/src/container/geometry.rs` | Segment count, stored size, covering segments, stored ranges. |
| `crates/crypto/src/container/ranges.rs` | Segment nonce, segment seal and open, plaintext range reads. |
| `crates/crypto/src/container/streaming.rs` | `ContainerEncoder` and `ContainerDecoder`. |
| `crates/crypto/src/secret.rs` | `SecretKey`, `SecretBytes`, constant-time compare. |
| `crates/crypto/src/hash.rs` | BLAKE3 hashing of stored bytes. |
| `crates/crypto/src/compress.rs` | zstd compression and bounded decompression. |
| `crates/crypto/src/error.rs` | Stable `crypto.*` error codes and kinds. |

The crate is used by:

| Crate | Use |
| --- | --- |
| [vault](../crates/vault.md) | Compresses, encrypts, and decodes snapshot and change-record objects. |
| [storage](../crates/storage.md) | Streams containers during upload and download, and hashes stored bytes. |
| [app](../crates/app.md) | Seals and opens envelopes, derives per-file keys, creates recovery material. |
| [provider-local](../crates/provider-local.md) | Decodes headers and reads covering ranges from its local object store. |

`types` supplies `AppHash`, `KeyVersion`, `BindingId`, and the id types; [support](../crates/support.md) supplies `AppConfig`, `BoundedU32`, and `Rng`. The full crate surface is documented on the [types crate page](../crates/types.md) and the [crypto crate page](../crates/crypto.md).

Rustdoc entry points: [`derive_envelope_key`](../api/crypto/fn.derive_envelope_key.html), [`derive_file_key`](../api/crypto/fn.derive_file_key.html), [`seal_envelope`](../api/crypto/fn.seal_envelope.html), [`open_envelope`](../api/crypto/fn.open_envelope.html), [`encrypt_container`](../api/crypto/fn.encrypt_container.html), [`read_plaintext_range_stored`](../api/crypto/fn.read_plaintext_range_stored.html), [`EnvelopeKeys`](../api/crypto/struct.EnvelopeKeys.html), [`SecretKey`](../api/crypto/struct.SecretKey.html), and [`Error`](../api/crypto/enum.Error.html).

```mermaid
flowchart TD
    T["types<br/>AppHash, KeyVersion, ids"] --> C["crypto"]
    S["support<br/>AppConfig, Rng"] --> C
    C --> V["vault<br/>snapshot and record codec"]
    C --> ST["storage<br/>streaming, hashing"]
    C --> A["app<br/>envelopes, recovery, per-file keys"]
    C --> PL["provider-local<br/>header and ranges"]
```

## Rules and invariants

- A symmetric key is 32 bytes. A `LookupId` is 16 bytes. `AppHash` is 32 bytes.
- The four HKDF labels are exact byte strings: `unifs/envelope/v1`, `unifs/recovery/lookup/v1`, `unifs/recovery/enc/v1`, and `unifs/file/v1`. Changing a label or its input layout is a format change.
- `KeyVersion(0)` is invalid in an envelope, in a container header, and in `derive_file_key`.
- An envelope carries one or two Vault Keys and exactly one File Key. Versions are unique within each list.
- Every header is authenticated as associated data. A segment's nonce also commits to its index and to whether it is the final segment.
- Argon2 bounds are checked before derivation, on both seal and open.
- Container segment sizes are in `1..=16_777_216` bytes and are fixed for the whole object.
- The stored size of a container is exactly `57 + plaintext_len + 16 * segment_count`.
- Decompression is bounded by the caller. It never accepts an output larger than the stated limit.
- `SecretKey`, `SecretBytes`, and `RecoveryKey` zeroize on drop and redact their `Debug` output. `SecretKey` and `RecoveryKey` also compare in constant time.
- Errors carry a stable code and kind, never a password, key, recovery text, or provider response. The codes and their handling are described in [Error model](error-model.md).
- Randomness is injected. The crate never calls the operating system RNG directly.

```mermaid
flowchart TD
    A["stored bytes"] --> B["parse header<br/>magic, version, KDF id"]
    B --> C["check limits<br/>body cap, segment size"]
    C --> D["derive key<br/>Argon2 bounds first"]
    D --> E["AEAD open<br/>header is associated data"]
    B --> H["container only:<br/>content type and binding"]
    H --> E
    E --> F["decode CBOR or plaintext"]
    F --> G["payload checks<br/>revision, vault id, size"]
```

## Limitations and trade-offs

- **Vault Key rotation does not re-encrypt files.** Files are encrypted under per-file keys derived from the File Key, not under the Vault Key. Rotation rewrites vault objects only; see [Vault Key rotation and password change](vault-key-rotation.md).
- **The File Key is not rotated.** Vault Key rotation copies the File Key list unchanged (`crates/app/src/vault_rotation/rotate.rs`). Anyone who obtains the File Key can derive the per-file key for any file whose node id they know; the node id is also the plaintext binding id in the container header.
- **Authentication failure is one error.** `crypto.integrity.aead` means a wrong key or altered ciphertext; the crate cannot tell which. The caller's context, such as an unlock attempt, supplies the meaning.
- **An older genuine envelope is still authentic.** The tag proves who sealed the envelope and that its bytes are intact, not that it is the newest revision. Rollback detection belongs to sync and selection.
- **The recovery checksum is two bytes.** It catches typing mistakes. It does not resist a deliberate forgery; the recovery copy's AEAD does that.
- **Nonce uniqueness rests on random prefixes.** Each container header draws a fresh 19-byte prefix, and each envelope draws a fresh 24-byte nonce. Collision probability is negligible, but the scheme has no global counter.
- **The envelope body cap limits future growth.** A 4096-byte ciphertext cap leaves room for the current two-Vault-Key, one-File-Key list. A wider key list would need a new format version.
- **Argon2 cost is paid on every password open and every envelope seal.** The default policy is 65_536 KiB, 3 iterations, and 4 lanes. Raising it slows unlock and recovery on every device; lowering it weakens resistance to offline guessing.
- **KDF bounds are code constants.** `Argon2Limits::from_config` ignores the configuration. If the constants are narrowed later, an envelope sealed under a now-out-of-range policy cannot be opened until the bounds change back. See [Configuration](configuration.md).
- **Stored hashes detect corruption, not authorship.** BLAKE3 over stored bytes proves that the bytes match a recorded hash. The trust in that recorded hash comes from the vault, not from the hash function.

```mermaid
flowchart TD
    A["AEAD"] --> A1["integrity under a key"]
    A --> A2["not: wrong key vs tampering"]
    B["BLAKE3 stored hash"] --> B1["bytes match a recorded digest"]
    B --> B2["not: the digest is trustworthy"]
    C["Vault Key rotation"] --> C1["new Vault Key"]
    C --> C2["not: new File Key"]
    D["Argon2"] --> D1["offline guessing cost"]
    D --> D2["not: free unlocks"]
```

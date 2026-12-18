# Key hierarchy

## What it is

Unifs derives all vault keys from one password and one small object, the Key Envelope. The password derives an envelope key that opens the Key Envelope. The Key Envelope holds the Vault Key and the File Key, each with a key version. The File Key derives a separate key for every encrypted file.

```mermaid
flowchart TD
    PW["password"] --> ENV["Key Envelope"]
    RK["recovery key"] -.->|opens a copy| COPY["recovery copy"]
    COPY -.->|same key list| ENV
    ENV --> VK["Vault Key<br/>versioned"]
    ENV --> FK["File Key<br/>versioned"]
    FK --> PFK["per-file key"]
    VK --> VO["vault objects"]
    PFK --> FC["file containers"]
```

## Why the project uses it

- A password change must not touch file data. The password only wraps the Key Envelope, so a change re-seals one small object.
- The Vault Key can change without re-encrypting files. A new Key Envelope carries a new Vault Key version while files keep using the File Key.
- One File Key per vault keeps the stored key set small. Per-file derivation still gives every file its own container key.
- Recovery keys wrap the same key list. A recovery unlock yields exactly the keys the password would have yielded.
- An unlock downloads the Key Envelope first and uses it to read a snapshot. The object is small: a 67-byte header plus a body capped at 4096 bytes.

```mermaid
flowchart TD
    PW["one password"] --> E["one small Key Envelope"]
    E --> K["Vault Key + File Key"]
    K --> D["all vault objects and encrypted files"]
    PC["password change"] -->|re-seals| E
    RU["recovery unlock"] -->|re-seals| E
    KR["Vault Key rotation"] -->|new Vault Key version| E
    KR -.->|never touches| F["file data"]
    U["unlock"] -->|downloads first| E
    E -->|then reads| S["a snapshot"]
```

## How it works in Unifs

The key schedule turns the password into an envelope key, and the envelope into Vault Keys and the File Key.

```mermaid
flowchart TD
    PW["password"] --> ARG["Argon2id<br/>16-byte salt, policy from config"]
    ARG --> HKDF["HKDF-SHA256 over the 32-byte tag<br/>label unifs/envelope/v1"]
    HKDF --> EK["envelope key"]
    EK --> OPEN["open Key Envelope<br/>XChaCha20-Poly1305"]
    ENV["Key Envelope object"] --> OPEN
    OPEN --> KEYS["EnvelopeKeys"]
    KEYS --> VK["Vault Key<br/>version 1..2"]
    KEYS --> FK["File Key<br/>exactly 1"]
    FK --> DFK["derive_file_key<br/>FileId + key version"]
    RK["recovery key"] -. "copy key (unifs/recovery/enc/v1)" .-> COPY["recovery copy"]
    COPY -. "same EnvelopeKeys" .-> KEYS
```

### From password to envelope key

1. `seal_envelope` validates the Argon2 policy against the configured bounds, then draws a 16-byte salt and a 24-byte nonce from the injected RNG.
2. `derive_envelope_key` runs Argon2id (version `0x13`, 32-byte output) over the password and salt.
3. It runs HKDF-SHA256 over that tag with a 32-zero-byte salt and the label `unifs/envelope/v1`. The result is the 32-byte envelope key.
4. The key lists are CBOR-encoded and sealed with XChaCha20-Poly1305. The 67-byte header is the associated data.
5. `open_envelope` parses the header, checks magic, format version, KDF id and body size, derives the key from the header's salt and policy, authenticates the body, and decodes the lists.

### The Key Envelope format

| Offset | Field | Size |
| --- | --- | --- |
| 0 | Magic `UNFE` | 4 |
| 4 | Format version, big-endian, value 1 | 2 |
| 6 | Envelope revision, big-endian | 8 |
| 14 | KDF id, value 1 (Argon2id) | 1 |
| 15 | Argon2 memory, KiB, big-endian | 4 |
| 19 | Argon2 iterations, big-endian | 4 |
| 23 | Argon2 parallelism, big-endian | 4 |
| 27 | Argon2 salt | 16 |
| 43 | XChaCha20 nonce | 24 |
| 67 | XChaCha20-Poly1305 body and 16-byte tag | variable |

The header is clear text and authenticated. Changing the revision, the salt or the nonce makes the tag fail with `crypto.integrity.aead`. Changing an Argon2 parameter either fails the bounds check with `crypto.integrity.kdf_bounds` or derives a different envelope key and fails the tag.

The body is a CBOR map with two fields, `vault_keys` and `file_keys`. Each list entry is `{ version, key }`, where `key` is 32 raw bytes. Decoding rejects unknown fields and trailing bytes, and caps the body at 4096 bytes.

### Key lists and versions

| List | Count | Initial version | Key size |
| --- | --- | --- | --- |
| Vault Key | 1 or 2 | 1 | 32 bytes |
| File Key | exactly 1 | 1 | 32 bytes |

A rotation envelope carries two Vault Keys: the old version and the new version. A normal envelope carries one. Versions are `u32` and must be nonzero and distinct inside one list. `EnvelopeKeys::key_for_version` selects a key by purpose and version; a missing version returns `crypto.integrity.key_version`.

### Where each key is used

| Key | Protects | Version recorded in |
| --- | --- | --- |
| Vault Key | Vault snapshots and change records, including inline thumbnails | Container header `key_version`, and `SnapshotPayload.vault_key_version` |
| File Key | Input to the per-file key | Node record `key_version` |

A per-file key is `HKDF-SHA256(File Key, salt = FileId wire bytes, info = "unifs/file/v1" || key_version)` and has 32 bytes. Download derives the per-file key from the node's `key_version` without checking the File Key list; an unknown version derives a different key and authentication fails with `crypto.integrity.aead`. Plain files use no key.

The container header binds a snapshot or change record to the vault id and carries the key version, so a reader can pick the right Vault Key before decrypting. [File encryption](file-encryption.md) describes the container; [Cryptography](cryptography.md) lists the primitives.

### Versions and revisions

| Value | Type | Meaning | Changes on |
| --- | --- | --- | --- |
| Key version | `u32` | Version of one Vault Key or File Key | New random Vault Key on rotation; the File Key stays at version 1 |
| Envelope revision | `u64` | Revision of the Key Envelope object | Create writes 1; password change adds 1; rotation writes two envelopes, `+1` then `+1`; recovery unlock writes `+1` |

An envelope object is named `envelope-` followed by the revision as 20 zero-padded decimal digits. Unlock lists all envelopes and tries them newest revision first. Among envelopes with the same revision, the earliest `created_at` wins, then the smallest provider object id.

```mermaid
flowchart LR
    A["list envelope objects"] --> B["sort by revision descending"]
    B --> C{"same revision?"}
    C -- no --> D["try the newest"]
    C -- yes --> E["earliest created_at,<br/>then smallest object id"]
    E --> D
    D --> F{"opens with the password?"}
    F -- yes --> G["use its EnvelopeKeys"]
    F -- no --> H["try the next candidate"]
    H --> D
```

### Key storage at runtime

The opened key list is kept in `CoreState` as a CBOR blob. When `password_at_launch` is false, the same blob is stored in the OS credential store under the slot `unifs/<vault_id>/keys`. The default daemon uses this path, so it can restore an unlocked session at launch. With `password_at_launch` true, the blob stays in memory only and any stored blob is deleted. Unlocking from the Key Envelope rebuilds the blob if the store is empty.

## Where it lives in the code

| Concern | Location |
| --- | --- |
| Envelope seal and open, header layout | [`crates/crypto/src/envelope.rs`](../crates/crypto.md) |
| Key lists, CBOR encoding, version checks | [`crates/crypto/src/keys.rs`](../crates/crypto.md) |
| Argon2id, HKDF labels, per-file derivation | [`crates/crypto/src/key_schedule.rs`](../crates/crypto.md) |
| Secret types and constant-time compare | [`crates/crypto/src/secret.rs`](../crates/crypto.md) |
| `KeyVersion`, `EnvelopeRevision` | [`crates/types/src/scalar.rs`](../crates/types.md) |
| Key blob storage and key journal payloads | [`crates/app/src/state/keys.rs`](../crates/app.md) |
| Credential store slots | [`crates/credstore/src/slot.rs`](../crates/credstore.md) |
| Vault creation: versions 1 and revision 1 | [`crates/app/src/vault_create/`](../crates/app.md) |
| Envelope selection, container key version | [`crates/sync/src/envelope.rs`](../crates/sync.md), [`crates/vault/src/names.rs`](../crates/vault.md) |
| Default credential store and launch policy | [`crates/app/src/builder/mod.rs`](../crates/app.md), [`crates/daemon/src/main.rs`](../architecture.md) |

Rustdoc: [`EnvelopeKeys`](../api/crypto/struct.EnvelopeKeys.html), [`VersionedKey`](../api/crypto/struct.VersionedKey.html), [`KeyPurpose`](../api/crypto/enum.KeyPurpose.html), [`EnvelopeHeader`](../api/crypto/struct.EnvelopeHeader.html), [`OpenedEnvelope`](../api/crypto/struct.OpenedEnvelope.html), [`SecretKey`](../api/crypto/struct.SecretKey.html), [`derive_envelope_key`](../api/crypto/fn.derive_envelope_key.html), [`derive_file_key`](../api/crypto/fn.derive_file_key.html), [`KeyVersion`](../api/types/struct.KeyVersion.html), [`EnvelopeRevision`](../api/types/struct.EnvelopeRevision.html).

```mermaid
flowchart TD
    T["types<br/>KeyVersion, EnvelopeRevision"] --> C["crypto<br/>envelope, keys, schedule, secret"]
    T --> S["sync<br/>envelope selection"]
    T --> V["vault<br/>object names"]
    C --> A["app<br/>key blob, vault creation, flow"]
    V --> S
    A --> CS["credstore<br/>slots"]
    DA["daemon<br/>launch policy"] --> A
```

## Rules and invariants

- A key version is never zero. Versions inside one list are unique.
- A key list has at least one and at most two Vault Keys, and exactly one File Key.
- The header is authenticated as associated data. Revision, Argon2 policy, salt and nonce cannot be altered without failing the tag.
- Argon2 parameters must stay inside `19456..=524288` KiB, `2..=10` iterations, and `1..=16` parallelism. `seal_envelope` rejects a policy outside those bounds with `crypto.integrity.kdf_bounds`.
- The password is never stored. It exists only as command bytes and as input to Argon2id.
- Key material zeroizes on drop. `SecretKey`, `SecretBytes` and the key list redact `Debug`; the key blob is never logged.
- The CBOR key blob is capped at 4096 bytes, rejects unknown fields, and rejects trailing bytes.
- A file's `key_version` is recorded in the node and is not checked against the File Key list on download. The File Key is not rotated.
- An envelope revision increases. Callers treat an older genuine envelope as valid, so rollback to an older revision is not detected (see [Limitations](#limitations-and-trade-offs)).
- If `password_at_launch` is true, no key blob is persisted, and a stored blob from an earlier run is deleted.

```mermaid
flowchart TD
    A["open envelope"] --> B{"header: magic, version, KDF id?"}
    B -- no --> X["crypto.integrity error"]
    B -- yes --> C{"Argon2 policy in bounds?"}
    C -- no --> Y["crypto.integrity.kdf_bounds"]
    C -- yes --> D{"AEAD tag valid?"}
    D -- no --> Z["crypto.integrity.aead"]
    D -- yes --> E{"1-2 Vault Keys, 1 File Key,<br/>nonzero unique versions?"}
    E -- no --> W["rejected"]
    E -- yes --> F["EnvelopeKeys"]
```

## Limitations and trade-offs

- The File Key is a single root for all files and never rotates. An exposed File Key keeps working for old and new encrypted files. Rotating only the Vault Key limits the damage to vault objects.
- An envelope is not bound to a vault id. Any genuine envelope for the same password can be tried; the snapshot binding catches a wrong vault only when a snapshot is opened. Rolling back to an older genuine envelope is not detected.
- A password change cannot revoke a leaked key set. Someone who copied an envelope and knows the old password can still open that copy and obtain the same Vault and File Keys, which do not change.
- The Argon2 policy is stored in the clear and authenticated. An attacker can read the cost, and every unlock pays it. The bounds keep a hostile envelope from forcing an unbounded cost.
- `crypto.integrity.aead` covers both a wrong password and a tampered envelope. Only the caller's context turns it into `app.vault.invalid_password`.
- The credential store is optional. Without it, every launch needs the password; with it, the device holds a usable key blob until the slot is deleted.

```mermaid
flowchart TD
    FK["leaked File Key"] --> ALL["all files, old and new"]
    VK["leaked Vault Key"] --> VO["vault objects of that version"]
    VK --> ROT["rotation limits the damage"]
    PW["old password"] --> COPY["copied envelope still opens"]
    COPY --> FK
    COPY --> VK
    ROT -.->|cannot revoke| COPY
```

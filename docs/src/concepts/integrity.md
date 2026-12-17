# Integrity verification

## What it is

Integrity verification is the set of checks that a part's stored bytes are the bytes Unifs wrote and that the cloud object still holds them. It uses two hashes with different owners. The app hash is BLAKE3 over the stored bytes, computed by Unifs. The provider checksum is the provider's own checksum, which for Google Drive is MD5. Sizes and provider modification times are checked alongside them.

```mermaid
flowchart LR
    BYTES["stored bytes"] --> APP["app hash: BLAKE3 by Unifs"]
    BYTES --> PROV["provider checksum: MD5 on Drive"]
    APP --> PART["PartRecord app_hash and NodeRecord app_hash"]
    PROV --> PARTROW["PartRecord provider_hash"]
```

## Why the project uses it

A cloud object can be truncated, replaced, or changed outside Unifs, and a transfer can be corrupted between the app and the provider. The provider checksum is cheap and authoritative about what the provider received, but it only exists when the provider offers one, its algorithm is the provider's choice, and it says nothing about an object the provider did not write. The app hash is independent of the provider and covers exactly the bytes Unifs stored. The two are checked at different points: the provider checksum when an upload finishes and when a download starts, the app hash after the bytes have been read back.

```mermaid
flowchart TD
    subgraph APPSIDE["app hash"]
        A1["computed by Unifs"] --> A2["independent of the provider"]
    end
    subgraph PROVSIDE["provider checksum"]
        P1["computed by the provider"] --> P2["authoritative about what it received"]
    end
    A2 --> CHECK["checked after the bytes are read back"]
    P2 --> CHECK2["checked at upload finish and download start"]
```

## How it works in Unifs

### The two hashes

| Hash | Algorithm | Length | Computed by | Stored in |
| --- | --- | --- | --- | --- |
| App hash | BLAKE3 over stored bytes | 32 bytes | `crypto::StoredBytesHasher` during upload; `Blake3HasherFactory` in the pipeline | `PartRecord::app_hash` per part, `NodeRecord::app_hash` for the whole object |
| Provider checksum | Provider's algorithm (MD5 for Drive) | 16 bytes for MD5 | The provider | `PartRecord::provider_hash` |

Both cover stored bytes, which for an encrypted file means the container bytes: header, ciphertext segments and tags. Neither hashes plaintext.

The upload pass fills one buffer at a time and updates three hashers with the same bytes: the part's app hash, an MD5 hasher for the provider comparison, and the object's app hash. A piece that is resent after a failure is not hashed twice, because hashing happens when the buffer is filled, not when the piece is sent.

```mermaid
flowchart LR
    BUF["one filled buffer"] --> H1["part BLAKE3"]
    BUF --> H2["part MD5"]
    BUF --> H3["object BLAKE3"]
    H1 --> REC["PartRecord app_hash and NodeRecord app_hash"]
    H2 --> REC2["PartRecord provider_hash"]
```

### Upload checks

After `session.finish()` returns an [`ObjectInfo`](../api/provider_api/struct.ObjectInfo.html), [`verify_uploaded_part`](../api/storage/fn.verify_uploaded_part.html) runs:

| Check | Condition | Failure |
| --- | --- | --- |
| Size | `info.size == part.byte_length` | `storage.verify.provider_size` (`Integrity`) |
| Provider checksum | Only when `info.checksum` is `Some`: it must equal the MD5 of the part's stored bytes | `storage.verify.checksum` (`Integrity`) |

The part's app hash is finalised at that moment and written to the journal with `PartFinished`, then into the part record at commit. Nothing compares it during upload, because only the app knows it. A provider that reports no checksum passes the checksum check with the size check alone.

The same pass enforces layout: the confirmed offset must reach `part.byte_length` (`storage.transfer.incomplete`), and the feed must be exhausted exactly at the object's stored size. A source that yields more or fewer bytes than `plaintext_size` fails with `storage.plan.invalid_layout`.

```mermaid
flowchart TD
    F["session.finish returns ObjectInfo"] --> S{"size equals part length?"}
    S -- no --> E1["storage.verify.provider_size"]
    S -- yes --> C{"provider checksum present?"}
    C -- no --> OK["upload accepted on size alone"]
    C -- yes --> M{"equals MD5 of the stored bytes?"}
    M -- no --> E2["storage.verify.checksum"]
    M -- yes --> OK
```

### Download checks

Before any byte is streamed, every part is `stat`ed and compared by [`verify_part_metadata`](../api/storage/fn.verify_part_metadata.html):

| Check | Condition | Flag |
| --- | --- | --- |
| Size | `info.size == record.byte_length` | `ProviderSizeMismatch` |
| Provider checksum | When the record has a provider hash: the provider must report one and it must be equal | `ChecksumMismatch` |
| Modification time | `info.modified_at == record.provider_modified_at`, exact | `MetadataMismatch` |

The modification-time check notices an object touched after upload even when its content matches; the checksum check notices content that changed while the timestamp stayed the same.

```mermaid
flowchart TD
    A["stat every part"] --> B{"size, checksum and modified_at match?"}
    B -- no --> F["FlagReason: ProviderSizeMismatch, ChecksumMismatch or MetadataMismatch"]
    B -- yes --> C["stream and decode"]
    C --> D{"app hash and length match?"}
    D -- no --> G["AppHashMismatch, DownloadShort or DecodeFailed"]
    D -- yes --> E["part complete"]
```

While streaming, each part is read to its recorded length. At the end of the part the app hash is recomputed from the bytes actually received and compared with `PartRecord::app_hash` when that field is present. A different digest flags the file with `AppHashMismatch`; a part that ends early flags it with `DownloadShort`. Because parts tile the stored object, checking every part covers every stored byte.

For encrypted files the decoder also verifies the container on the way through. The header is bound to the content type, the file id and a fixed binding number (`ContainerContentType::File`, the file's `BindingId`, `0`), so a part from another file does not decode. Each segment is opened with AEAD; a wrong key, a modified tag or a modified byte fails. Any decoder failure is flagged as `DecodeFailed`. The decoder also checks that the produced plaintext length equals `ObjectProfile::plaintext_size`.

The flag reasons are exactly `MetadataMismatch`, `ProviderSizeMismatch`, `ChecksumMismatch`, `AppHashMismatch`, `DownloadShort` and `DecodeFailed` ([`FlagReason`](../api/storage/enum.FlagReason.html)).

The diagram shows where the two hashes are computed and compared: upload checks the provider's size and checksum, download checks metadata and then recomputes the app hash, and a mismatch is an error on upload or a flag on download.

```mermaid
flowchart TD
    subgraph UP["upload"]
        A["stored bytes"] --> B["BLAKE3 part and object hash + MD5"]
        B --> C["upload, finish: size and provider checksum"]
        C --> D{"match?"}
        D -- no --> E["storage.verify.* error"]
        D -- yes --> F["part app hash recorded"]
    end
    subgraph DOWN["download"]
        G["stat: size, provider checksum, modified_at"] --> H{"match?"}
        H -- no --> I["FlagReason"]
        H -- yes --> J["read and decode part"]
        J --> K{"app hash and length match?"}
        K -- no --> I
        K -- yes --> L["part complete"]
    end
```

### What the app does with a flag

A flagged download returns `Ok` from the pipeline with `flagged: Some(reason)` and no plaintext. `app` writes to a temporary `<name>.unifs-part` file, removes it on a flag, and commits `NodeStatus::Flagged` for the node before returning `app.file.flagged` ([app](../crates/app.md)). The file is then listed as flagged. The flag reason itself is kept in memory for the session; the persisted state is the node status.

```mermaid
flowchart TD
    P["download pipeline"] --> F{"flag reason?"}
    F -- no --> OK["plaintext to the sink"]
    F -- yes --> TMP["write the temporary .unifs-part file"]
    TMP --> DEL["delete the temporary file"]
    DEL --> STATUS["commit NodeStatus::Flagged"]
    STATUS --> ERR["return app.file.flagged"]
    ERR --> KEEP["reason kept in memory for the session"]
```

### Vault and recovery objects

Vault snapshots and change records do not use the part pipeline. They use the container format: a 57-byte header, authenticated segments, and the key that decrypts them. Envelopes and recovery copies have their own sealed formats and keys. Two size limits guard decoding: `vault.decode_limit_bytes` (128 MiB) and `vault.object_limit_bytes` (256 MiB). A range read of a vault object fetches the 57-byte header first to learn its key version.

```mermaid
flowchart LR
    V["vault object"] --> H["57-byte container header"]
    H --> KV["key version"]
    KV --> KEY["Vault Key from the keyring"]
    V --> D["decode capped by vault.decode_limit_bytes"]
    V --> O["download capped by vault.object_limit_bytes"]
    KEY --> D
```

### Database shape checks

When a part list is applied to the projection, `validate_parts` requires contiguous offsets from 0, part indices matching their position, an existing account for each part, and a total equal to the node's `stored_size_bytes` when that field is set. [`PartRecord`](../api/types/struct.PartRecord.html) itself requires a non-zero length, a valid object id and timestamp, and, when present, a 16-byte MD5 provider hash and a 32-byte app hash.

```mermaid
flowchart LR
    P["PartRecord list"] --> V["validate_parts"]
    V --> C1["contiguous byte offsets from 0"]
    V --> C2["part index matches position"]
    V --> C3["account exists"]
    V --> C4["sum equals stored_size_bytes when set"]
```

## Where it lives in the code

| Area | Path |
| --- | --- |
| Part and object hashers, streaming encode/decode | `crates/storage/src/transform/` ([storage](../crates/storage.md)) |
| Size and checksum comparisons, download ranges, MD5 | `crates/storage/src/verify.rs` |
| Hash updates during upload, part finish | `crates/storage/src/upload/pieces.rs`, `crates/storage/src/upload/orchestration.rs` |
| Metadata pass, part hash pass, flag path | `crates/storage/src/download/mod.rs`, `crates/storage/src/download/window.rs` |
| BLAKE3 hasher | `crates/crypto/src/hash.rs` ([crypto](../crates/crypto.md)) |
| Hash types and shape rules | `crates/types/src/hash.rs`, `crates/types/src/records/part.rs` ([types](../crates/types.md)) |
| Drive MD5 parsing and object metadata | `crates/provider-gdrive/src/drive.rs` ([provider-gdrive](../crates/provider-gdrive.md)) |
| Node hashes after upload, flagged node after download | `crates/app/src/files/upload.rs`, `crates/app/src/files/download.rs` ([app](../crates/app.md)) |
| Projection validation | `crates/db/src/apply/parts.rs` ([db](../crates/db.md)) |

```mermaid
flowchart TB
    subgraph STORAGE["storage"]
        TRANS["transform/: hashers, encode and decode"]
        VERIFY["verify.rs: size, checksum, ranges"]
        UP["upload/: pieces and orchestration"]
        DOWN["download/: metadata pass, window"]
    end
    subgraph BASES["types, crypto, db"]
        TYPES["types: hash and PartRecord rules"]
        CRYPTO["crypto: BLAKE3"]
        DB["db: validate_parts"]
    end
    subgraph APP["app and provider"]
        APP["app: node hash, flagged status"]
        GDRIVE["provider-gdrive: MD5 metadata"]
    end
    UP --> TRANS
    DOWN --> TRANS
    DOWN --> VERIFY
    TRANS --> CRYPTO
    TYPES --> UP
    DB --> UP
    GDRIVE --> VERIFY
    APP --> UP
    APP --> DOWN
```

## Rules and invariants

- The app hash is always BLAKE3 over stored bytes and is 32 bytes.
- The provider checksum is the provider's algorithm; for the current Drive path it is MD5 with a 16-byte digest.
- Hashes are never taken over plaintext.
- A provider checksum is compared only when the record and the provider both supply one. A missing checksum is not a mismatch.
- The provider modification time comparison is exact, not a tolerance.
- Every part is checked for size and metadata before a download starts.
- A content mismatch is a flag, not an error. Provider, source and sink failures remain errors.
- A flagged file returns no plaintext and ends with status `Flagged`.
- The upload path always writes `PartRecord::app_hash` and the node app hash; the record type allows `None`, but the upload path never writes it.
- Part records tile the stored object exactly; that is what makes per-part app hashes cover the whole file.

```mermaid
flowchart TD
    H["hash"] --> SB["always stored bytes, never plaintext"]
    SB --> B3["app hash: BLAKE3, 32 bytes"]
    SB --> MD5["provider checksum: provider algorithm, MD5 on Drive"]
    MD5 --> BOTH{"record and provider both supply one?"}
    BOTH -- no --> SKIP["not a mismatch"]
    BOTH -- yes --> CMP["compare exactly"]
    CMP --> FLAG{"content mismatch?"}
    FLAG -- yes --> F["flag: no plaintext, status Flagged"]
    FLAG -- no --> DONE["part complete"]
```

## Limitations and trade-offs

- **MD5 is a corruption check, not a substitution check.** It reliably catches accidental damage. It does not resist a deliberate collision; the independent app hash is the stronger check.
- **The app hash is checked only after the bytes are read.** A full download writes decoded plaintext to its sink as it goes and compares the part hash at the end of the part. `app` limits the exposure by writing to a temporary file and deleting it on a flag, but the bytes did reach local disk.
- **Range reads verify less.** The window path checks part metadata first and authenticates the covering segments, but it computes no app hash for the fetched region. Damage in untouched segments is found on a later access.
- **Plain files rely on these hashes alone.** No AEAD protects them; if the vault record is intact, a changed object is detected, but there is no second, independent proof.
- **Detection happens on access.** There is no scheduled integrity scan; an object changed while the app is idle is found the next time the file is opened.
- **Upload verification trusts the provider's answer.** There is no read-back of the object after `finish()`. A provider that reports the wrong size or checksum fails the upload, but a provider that reports nothing is accepted on size alone.
- **Vault object download reads before it rejects.** `download_object` in `crates/app/src/objects.rs` checks each chunk against `vault.object_limit_bytes` before appending, so the buffer never exceeds the limit, but an oversized object has already cost one 8 MiB read when it is rejected.
- **A provider-side metadata change may look like tampering.** Any change to `modifiedTime` with unchanged content flags the file, because the comparison is exact.

```mermaid
flowchart TD
    subgraph STRONG["strong checks"]
        S1["app BLAKE3 after read-back"]
        S2["AEAD per segment for encrypted files"]
    end
    subgraph WEAK["weaker or partial"]
        W1["MD5: corruption only"]
        W2["range reads: no app hash for the region"]
        W3["upload: no read-back, trusts finish"]
        W4["plain files: hashes only"]
    end
    subgraph LATE["late"]
        L1["detected on access, not by a scan"]
        L2["modifiedTime change flags as tampering"]
    end
    STRONG --> BOUND["bounds: bytes can reach local disk before a flag"]
    WEAK --> BOUND
    LATE --> BOUND
```

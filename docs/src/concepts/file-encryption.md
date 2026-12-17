# File encryption

## What it is

Every file node records an `EncryptionMode`: `Encrypted` or `Plain`. An encrypted file is stored as an authenticated, segmented container under a per-file key. A plain file is stored byte for byte. This page describes the mode choice, the per-file key, the container layout, the upload and download paths, and range reads.

The Key Envelope is a separate object. It holds the File Key, but it is not the file container; see [Cryptography](cryptography.md) and [Key hierarchy](key-hierarchy.md).

```mermaid
flowchart TD
    N["file node<br/>EncryptionMode"] --> E["Encrypted"]
    N --> P["Plain"]
    E --> E1["per-file key"]
    E1 --> E2["segmented container<br/>57-byte header + sealed segments"]
    P --> P1["bytes stored as they are"]
```

## Why the project uses it

The provider is not trusted with file contents. At the same time, files can be large, a download can be interrupted, and a caller may want to read a small byte range. A segmented container lets Unifs authenticate each segment on its own, decrypt only the segments that cover a requested range, and stream both upload and download with bounded memory. The per-file key binds each container to one node and one key version without storing a key per file.

A plain mode exists so the user can choose unencrypted storage. The choice is explicit and recorded per file, so the download path never guesses.

```mermaid
flowchart TD
    A["untrusted provider"] --> B["authenticate every segment"]
    C["large file"] --> D["stream with bounded memory"]
    E["a small byte range"] --> F["decrypt only covering segments"]
    G["one node, one key version"] --> H["per-file key from File Key + FileId"]
    I["user may want plain"] --> J["explicit mode per file"]
```

## How it works in Unifs

### Choosing the mode

`EncryptionMode` has two wire values: `Encrypted` is `"encrypted"` and `Plain` is `"plain"` (`crates/types/src/enums.rs:74`). The value is stored on `NodeRecord::encryption_mode` (`crates/types/src/records/node.rs:40`) and is set when the node is created. No app command writes a different mode later.

The vault has a default in `StorageConfig::encryption_default`. Vault creation sets it, and `Command::SetEncryptionDefault` changes it through a `VaultOp::ConfigChanged` patch (`crates/app/src/files/mutations.rs:168-178`). `Command::UploadFiles` carries an optional override (`crates/protocol/src/command.rs:22`). The settings UI toggles the vault default between Encrypted and Plain (`crates/ui-nsh/src/components/settings/uploads.rs`); the current upload UI sends no per-batch override.

The override applies to the whole upload command, not to each file inside it. Create folder copies the current default into the new folder record, but a folder has no stored bytes.

The code has no in-place re-encryption path. Switching an existing file would require downloading its plaintext and uploading it again under the other mode.

### Per-file keys

The Key Envelope holds exactly one File Key with a version. For an encrypted upload, `app` reads `file_keys().first()`, records its version in `NodeRecord::key_version`, and derives the per-file key with that version (`crates/app/src/files/upload.rs:64`). Download derives with the version already stored on the node (`crates/app/src/files/download.rs:66-68`).

The per-file key is:

```text
HKDF-SHA256(
  ikm  = File Key,
  salt = FileId wire bytes,
  info = "unifs/file/v1" || KeyVersion as big-endian u32
)
```

`FileId` is an alias for `NodeId` (`crates/types/src/id.rs:81`). Renaming or moving a file keeps its node id, so the derived key and the container binding stay valid. A zero key version is rejected by `derive_file_key`.

Download does not look the recorded version up in the envelope; it derives with the number stored on the node. App-produced nodes record the envelope's current File Key version, so the two agree.

For a plain file, no key is derived and `UploadRequest::key` or `DownloadRequest::key` is `None`. The node still records a key version, but it is not used for the bytes.

| Mode | Stored bytes | Key | Stored size for plaintext length `L` |
| --- | --- | --- | --- |
| `Plain` | `L` bytes, unchanged | none | `L` |
| `Encrypted` | 57-byte header, then segments with tags | per-file key | `57 + L + 16 * segment_count` |

### Container layout

A container is a 57-byte header followed by segments, each sealed separately.

```mermaid
flowchart LR
    H["header<br/>57 bytes"] --> S0["segment 0<br/>S plaintext + 16-byte tag"]
    S0 --> S1["segment 1<br/>S plaintext + 16-byte tag"]
    S1 --> SN["final segment<br/>remainder + 16-byte tag<br/>last flag = 1"]
```

The diagram shows the general case. A file can have one segment, which is also the final segment.

The header is written in the clear. It is authenticated as associated data for every segment:

| Offset | Size | Field | Value |
| --- | --- | --- | --- |
| 0 | 4 | magic | `UNFC` |
| 4 | 1 | format version | `1` |
| 5 | 1 | content type | `1` file, `2` snapshot, `3` change record |
| 6 | 4 | key version | `u32`, big-endian, non-zero |
| 10 | 4 | segment size | `u32`, big-endian, `1..=16_777_216` |
| 14 | 16 | binding id | for a file, the `FileId` wire bytes |
| 30 | 8 | binding number | `0` for a file; the vault revision for vault objects |
| 38 | 19 | nonce prefix | random, from the injected RNG |

The geometry follows from the header:

| Quantity | Rule |
| --- | --- |
| Segment count | `1` when `L = 0`, otherwise `ceil(L / S)` |
| Stored size | `57 + L + 16 * count` |
| Stride between segment starts | `S + 16` |
| Plaintext length of segment `i` | `S` for every segment except the last; the last is `L - i * S` |
| Segment nonce | `prefix(19)`, then `i` as a big-endian `u32`, then `1` for the last segment or `0` otherwise |
| Segment bytes | ciphertext of the plaintext chunk, then a 16-byte tag |

An empty encrypted file is one segment with empty plaintext: `57 + 16 = 73` bytes and one provider object. An empty plain file has stored size `0`; placement returns no parts, so it creates no provider object.

### Writing a file

```mermaid
flowchart TD
    A["Pending node<br/>mode, File Key version, plaintext size"] --> B["commit to vault"]
    B --> C{"mode?"}
    C -- encrypted --> D["derive per-file key<br/>FileId + key version"]
    C -- plain --> E["no key"]
    D --> F["ObjectProfile<br/>segment size, plaintext size"]
    E --> F
    F --> G["stored size"]
    G --> H["placement over stored size"]
    H --> I["streaming upload<br/>header, sealed segments"]
    I --> J["provider objects<br/>MD5, BLAKE3, app hash"]
    J --> K["commit parts, stored size, app hash, Complete"]
```

1. `app` creates a `Pending` node with the chosen mode, the File Key version, the plaintext size, and the parent, then commits it to the vault.
2. For `Encrypted`, `app` derives the per-file key with `derive_file_key`.
3. It builds an `ObjectProfile` with the file id, key version, mode, `container.segment_size` from configuration, and `plaintext_size`.
4. `ContainerTransform::stored_size` returns `plaintext_size` for `Plain` and the container formula for `Encrypted`. Placement ([Placement and splitting](placement.md)) runs over the stored size, not the plaintext size, so quotas include the header and tags.
5. The streaming upload reads the local file through a plaintext source. For `Encrypted`, `ContainerEncoder` emits the header on the first output, then one sealed segment at a time. A full segment is held back until more data arrives or `finish` seals it as the last segment.
6. Each part becomes one provider object with a name made from 16 random bytes as 32 lowercase hex characters. Pieces are aligned to the provider's piece alignment. The pipeline computes MD5 for the provider checksum, BLAKE3 for each part, and one BLAKE3 hash over all stored bytes.
7. After the parts finish, `app` commits the parts when there are any, then `stored_size_bytes`, `app_hash`, and `NodeStatus::Complete`. The node's `app_hash` is a hash of stored bytes, which means ciphertext for an encrypted file.

A failure before the vault commit deletes the pending node. If the commit is in doubt, `app` checks whether it landed and cleans up unreferenced provider objects when it did not.

### Reading a file

```mermaid
flowchart TD
    A["load node and parts"] --> B["stat each part<br/>size, checksum, mtime"]
    B --> C{"all match?"}
    C -- no --> D["flag node<br/>app.file.flagged"]
    C -- yes --> E["open parts in order"]
    E --> F["decoder<br/>encrypted or plain"]
    F --> G{"exact plaintext size<br/>and final segment authentic?"}
    G -- no --> D
    G -- yes --> H["rename .unifs-part to destination"]
```

1. `app` rejects `Pending` and `Deleting` nodes, loads the parts, and derives the per-file key for an encrypted file.
2. It stats every part and compares the provider's size and modification time with the `PartRecord`, plus the checksum when the record carries one. A mismatch goes to the flag path.
3. A full download builds a `ContainerDecoder` for `Encrypted` or a plain decoder for `Plain`. It opens each part in order, reads chunks, hashes the stored bytes, pushes them through the decoder, and writes plaintext to the destination.
4. At the end of each part, the read length must equal `PartRecord::byte_length`. The part's BLAKE3 hash is compared when the record carries one.
5. At the end of the file, the decoder must produce exactly `plaintext_size` bytes. For an encrypted file the final segment must authenticate with the last flag set.
6. `app` writes to `<destination>.unifs-part` and renames it only after a successful decode. On a mismatch it removes the temporary file, marks the node `Flagged`, and returns `app.file.flagged`.

A content or metadata mismatch is not a storage error. Storage returns a `DownloadSummary` with `flagged = Some(reason)`; the in-memory `download` wrapper also returns empty plaintext. `app` records the status change.

### Range reads

A range read does not download the whole container. The arithmetic comes from the plaintext range and the segment size:

```mermaid
flowchart LR
    A["plaintext start, length"] --> B["first = start / S"]
    A --> C["last = (end - 1) / S"]
    B --> D["stored offset<br/>57 + first * (S + 16)"]
    C --> E["stored length<br/>covers first..last plus tags"]
    D --> F["fetch header + covering window"]
    E --> F
    F --> G["decrypt covering segments"]
    G --> H["slice the requested bytes"]
```

| Step | Calculation |
| --- | --- |
| Last plaintext byte | `end = start + length` |
| First covering segment | `first = start / S` |
| Last covering segment | `last = (end - 1) / S` |
| Stored offset | `57 + first * (S + 16)` |
| Stored length | `(last - first) * (S + 16) + last_plaintext_len + 16` |

For example, with `S = 65_536`, `L = 1_000_000`, `start = 70_000`, and `length = 100`, the range lies in segment 1. The stored offset is `57 + 65_552 = 65_609`, and the stored length is `65_552`, one full segment including its tag. Only that segment, plus the 57-byte header, is fetched; the segment is authenticated. The decoder then slices the plaintext at offset `70_000 - 65_536 = 4_464` and returns 100 bytes.

The download window path performs three separate operations:

1. For an encrypted file, fetch the 57-byte header at stored offset `0`. This also verifies the container binding against the node.
2. Fetch only the covering stored region through `plan_download_ranges`, which clips the region per part and opens each affected provider object with a `ByteRange`.
3. Decrypt the covering segments with `read_plaintext_range_stored` and return the requested slice.

Google Drive receives a `Range: bytes=start-last` header. If the server answers `200` instead of `206`, the download body discards the first `start` bytes locally, so the result is still correct but more bytes cross the network (`crates/provider-gdrive/src/provider/mod.rs:216`, `:232-242`).

For a non-empty range on a plain file, `stored_range` returns the request unchanged, no header is fetched, and `decode_range` requires the fetched slice to have exactly the requested length.

The current `DownloadFile` command always asks for the whole file (`range: None` in `crates/app/src/files/download.rs:129`). Storage implements the range path and pipeline tests exercise it; no shipped UI action requests a range today.

### Vault objects in the same container

Vault snapshots and change records use the same container with different content types: `Snapshot` is `2` and `ChangeRecord` is `3`. Their binding id is the `VaultId` and their binding number is the vault revision. Their plaintext is compressed with zstd before encryption and decompressed with a caller limit after decryption.

`encode_snapshot` and `encode_change_record` write canonical CBOR, compress it at the configured zstd level (`1..=22`, default `3`), then build the container header and encrypt. Decoding checks the content type and binding, decrypts, decompresses within `vault.decode_limit_bytes` (default 128 MiB), decodes the CBOR, and checks the vault id and revision; a snapshot also checks the payload key version against the header. The downloaded vault object itself is capped by `vault.object_limit_bytes` (default 256 MiB). The payload format is described in [Master Vault](master-vault.md); the sequence of objects is described in [Sync protocol](sync-protocol.md).

File contents do not pass through zstd. Only vault metadata objects do.

## Where it lives in the code

The format lives in [crypto](../crates/crypto.md), the transfer pipelines in [storage](../crates/storage.md), the wiring in [app](../crates/app.md), vault object encoding in [vault](../crates/vault.md), the record types in [types](../crates/types.md), and the Google Drive body in [provider-gdrive](../crates/provider-gdrive.md).

| Path | Contents |
| --- | --- |
| `crates/types/src/enums.rs` | `EncryptionMode` and its wire strings. |
| `crates/types/src/records/node.rs` | `encryption_mode`, `key_version`, `stored_size_bytes`, `app_hash`, `status`. |
| `crates/crypto/src/container/header.rs` | 57-byte header, content type, binding check. |
| `crates/crypto/src/container/geometry.rs` | Segment count, stored size, covering segments, stored ranges. |
| `crates/crypto/src/container/ranges.rs` | Segment nonce, segment decrypt, plaintext range read. |
| `crates/crypto/src/container/streaming.rs` | `ContainerEncoder` and `ContainerDecoder`. |
| `crates/crypto/src/container/mod.rs` | Whole-buffer encrypt and decrypt. |
| `crates/crypto/src/key_schedule.rs` | `derive_file_key`. |
| `crates/storage/src/transform/container_transform.rs` | Mode dispatch, stored size, encode, decode, range mapping, binding check. |
| `crates/storage/src/transform/objects.rs` | Streaming plain and encrypted object encoders and decoders. |
| `crates/storage/src/upload/orchestration.rs` | Upload pipeline, placement, hashing, provider sessions. |
| `crates/storage/src/upload/pieces.rs` | Piece streaming, retries, rollback. |
| `crates/storage/src/download/mod.rs` | Full download, metadata checks, flag path. |
| `crates/storage/src/download/window.rs` | Range download, header prefix, covering window. |
| `crates/storage/src/verify.rs` | Part metadata checks, download range planning, MD5, upload verification. |
| `crates/vault/src/stored.rs` | Snapshot and change-record encoding and decoding in the container. |
| `crates/app/src/files/upload.rs` | Mode choice, node creation, per-file key, upload call, commit. |
| `crates/app/src/files/download.rs` | Key derivation, profile, download call, temp file, flag handling. |
| `crates/app/src/files/mutations.rs` | `set_encryption_default`. |
| `crates/provider-gdrive/src/download.rs` | Download body that caps each chunk to the remaining window. |
| `crates/provider-gdrive/src/provider/mod.rs` | `Range` header, `200` fallback, `content-range` check. |

`crates/provider-gdrive/src/range.rs` parses the `bytes=0-N` header on a `308` upload response to learn the confirmed upload offset. It is unrelated to read ranges.

Rustdoc entry points: [`EncryptionMode`](../api/types/enum.EncryptionMode.html), [`derive_file_key`](../api/crypto/fn.derive_file_key.html), [`ContainerHeader`](../api/crypto/struct.ContainerHeader.html), [`ContainerEncoder`](../api/crypto/struct.ContainerEncoder.html), [`ContainerDecoder`](../api/crypto/struct.ContainerDecoder.html), [`segments_covering`](../api/crypto/fn.segments_covering.html), [`stored_range_for_segments`](../api/crypto/fn.stored_range_for_segments.html), [`read_plaintext_range_stored`](../api/crypto/fn.read_plaintext_range_stored.html), [`ObjectProfile`](../api/storage/struct.ObjectProfile.html), [`ContainerTransform`](../api/storage/struct.ContainerTransform.html), [`upload_stream`](../api/storage/fn.upload_stream.html), [`download_to`](../api/storage/fn.download_to.html), [`verify_part_metadata`](../api/storage/fn.verify_part_metadata.html), [`encode_snapshot`](../api/vault/fn.encode_snapshot.html), and [`decode_snapshot`](../api/vault/fn.decode_snapshot.html).

```mermaid
flowchart TD
    T["types<br/>EncryptionMode, NodeRecord"] --> C["crypto<br/>header, geometry, ranges, streaming"]
    C --> S["storage<br/>transform, upload, download"]
    S --> A["app<br/>mode choice, key, commit"]
    C --> V["vault<br/>snapshot and record codec"]
    S --> PA["provider-api"]
    G["provider-gdrive<br/>range header, body"] --> PA
```

## Rules and invariants

- The transfer code treats `EncryptionMode` as fixed at node creation. No app command changes it for an existing node without a re-upload.
- An encrypted file uses exactly one per-file key: `HKDF-SHA256(File Key, FileId, "unifs/file/v1" || version)`.
- `KeyVersion(0)` is invalid in a container header and in `derive_file_key`.
- The header is authenticated as associated data for every segment. Its content type, key version, segment size, binding, and nonce prefix cannot change unnoticed.
- A file container must have content type `File`, binding id equal to its `FileId`, and binding number `0`.
- A vault object must have content type `Snapshot` or `ChangeRecord`, binding id equal to the `VaultId`, and binding number equal to its revision.
- Segment size is in `1..=16_777_216` bytes and is constant for the whole object.
- Segment index and the final flag are part of the nonce. Removing, appending, or swapping a segment fails authentication.
- The stored size is exactly `57 + plaintext_len + 16 * segment_count`.
- A plain file stores exactly `plaintext_size` bytes. A whole download rejects any other length, and a range returns exactly the requested length.
- A range must be non-empty and must end at or before `plaintext_size`.
- Every part must match its recorded size and provider modification time; a recorded provider checksum must also match.
- On a full download, a recorded part app hash must match the BLAKE3 hash of the stored bytes read for that part. The range path does not compute part hashes.
- The per-file key is derived on demand and never stored.
- Secrets stay inside `crypto` types. Storage receives them as borrowed `SecretKey` values and never derives or persists them.

```mermaid
flowchart TD
    A["read request"] --> B{"mode?"}
    B -- plain --> C["exact requested length"]
    B -- encrypted --> D["header: type File,<br/>binding FileId, number 0"]
    D --> E{"full or range?"}
    E -- full --> F["stat every part<br/>size, mtime, checksum, app hash"]
    E -- range --> G["authenticate covering segments only"]
    F --> H["decode, exact expected length"]
    G --> H
```

## Limitations and trade-offs

- **The mode field is not enforced by the vault schema.** `NodeRecordPatch::encryption_mode` exists (`crates/types/src/records/node.rs:79`) and the vault applies it (`crates/vault/src/state/apply.rs:122-123`), but no app command sets it after creation. A patch that changed it without re-uploading would leave the record and the stored bytes disagreeing; the download then fails and flags the node rather than returning wrong bytes.
- **Plain mode provides no confidentiality.** The provider stores the bytes and their size, and a tool with access to the provider can read them. This is the point of the mode.
- **Plain mode does not guarantee a directly readable object.** A plain file can still be split across parts, so no single provider object may hold the whole file.
- **Encrypted mode hides content, not shape.** The provider sees object count, part sizes, timing, and total size. It can also read the plaintext 57-byte header, including the content type, key version, segment size, the node id used as binding id, and the nonce prefix.
- **File contents are not compressed.** zstd is applied to vault metadata only; the file container stores plaintext segments as they are. Compressible files therefore use more provider space than they would with compression.
- **One File Key protects every file.** The File Key is not rotated; rotation copies the File Key list unchanged (`crates/app/src/vault_rotation/rotate.rs`). Each per-file key is a deterministic function of that File Key and the node id, and the node id is visible as the container's binding id. A leaked File Key therefore exposes every file whose container an observer can reach. See [Vault Key rotation and password change](vault-key-rotation.md).
- **There is no deduplication.** A fresh random nonce prefix per container and a per-file key mean the same plaintext encrypts to different bytes in different files, so the provider cannot deduplicate parts.
- **A range read authenticates only the fetched segments.** Damage in an unfetched segment is invisible until a later read touches it. The part-level app hash is not checked on the range path at all.
- **Range arithmetic uses the current segment size.** `app` fills `ObjectProfile::segment_size` from `container.segment_size` at download time (`crates/app/src/files/download.rs:76`), while the container header keeps the size used at upload (`crates/crypto/src/container/header.rs:109-110`). Changing the setting after files exist can make range reads compute the wrong stored window and fail. Full downloads are unaffected because the decoder reads the segment size from the header.
- **The vault's segment-size field does not drive transfers.** `StorageConfig::container_segment_size_bytes` is persisted and validated (`crates/types/src/config.rs:14`, `:47-49`), but upload, download, and vault object encoding read `AppConfig::container_segment_size` (`crates/app/src/files/upload.rs:138`, `crates/app/src/files/download.rs:76`, `crates/app/src/commit.rs:28`). The stored value has no effect on new containers today.
- **A part of a multi-part file is not a complete container.** Only the first part contains the container header, and every later part starts mid-stream. Losing the first part loses the ability to decrypt the rest, even if the bytes survive.
- **Files can be split across accounts.** A file may span several provider objects and several accounts; when it does, no single provider holds the complete container. The provider also cannot find an object by the user's file name; object names are 16 random bytes rendered as hex.
- **There is no redundancy across accounts.** Losing an account loses the parts stored in it. Five recovery copies protect keys, not file bytes.
- **Verification is on-demand.** There is no scheduled integrity scan. An externally modified or deleted part is noticed only when the file is downloaded or otherwise read. See [Integrity verification](integrity.md).
- **Ranges are not exposed in the UI.** The storage layer implements them and tests cover them, but `DownloadFile` always requests the whole file today.
- **Interrupted parts are not resumed by the app.** `storage::resume_part` exists and tests cover it, but no `crates/app/src` caller uses it. For an encrypted part it needs the exact stored bytes produced by the original encoder, including the original header, not only the plaintext.
- **Every segment adds 16 bytes, and every encrypted file adds 57.** The fixed overhead is small for large files and visible for tiny ones: an empty encrypted file is 73 bytes.
- **Parts upload one at a time.** The journal records one confirmed piece at a time and part order is fixed, which makes resume simple but limits upload throughput for a single file.

```mermaid
flowchart LR
    E["encrypted file"] --> H["hidden"]
    E --> V["visible"]
    H --> H1["content"]
    V --> V1["object count"]
    V --> V2["part sizes and timing"]
    V --> V3["header: key version, segment size, node id"]
```

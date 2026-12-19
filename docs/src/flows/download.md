# Download

Download rebuilds a file from its part records, verifies the stored bytes and writes plaintext to a local path. It reads the vault projection but, on success, does not change the vault.

## Trigger

The row menu of a file entry offers **Download** (`actions_for_entry` in `crates/ui-nsh/src/ui/file_row.rs`); folder rows have no Download item. It opens a native save dialog (`SaveDialog` through `pick_save_path` from `nsh_core`) with the file name as the suggested name.

The chosen path becomes `destination`. The UI submits `Command::DownloadFile { file_id, destination }` with a new `RequestId` immediately after the dialog returns. There is no separate confirmation step.

Cancelling the dialog submits nothing. Any core client can submit the same command.

```mermaid
flowchart TD
    A["File row menu: Download"] --> B["Native save dialog with the file name"]
    B -->|"Cancel"| C["Nothing submitted"]
    B -->|"Path chosen"| D["destination is the chosen path"]
    D --> E["Command::DownloadFile with file_id and destination"]
    E --> F["New RequestId; no confirmation step"]
```

## Steps

1. **client → protocol.** The client wraps `Command::DownloadFile` in a `CommandEnvelope` and listens on the request event stream. The core answers `RequestEvent::Accepted`.

2. **protocol → app.** `dispatch::run_command` registers the operation and calls `commands::execute`, which routes to `files::download_file`. It requires an unlocked session. The node must exist, be a file, and not be `Pending` or `Deleting`; a `Flagged` node may be downloaded again.

3. **app → db.** It loads the node record and all `PartRecord` rows for the file.

4. **app → crypto.** For `Encrypted`, it derives the per-file key from the File Key and the node's stored key version. It builds an `ObjectProfile` with the file id, key version, mode, `container.segment_size` and the node's plaintext size.

5. **app → ports (filesystem).** It opens `<destination>.unifs-part` for writing and wraps the handle in a `LocalSink`. The system filesystem port creates missing parent directories here.

6. **app → storage.** `download_to` receives the parts, `range: None`, a chunk size of `min(transport.piece_size, 16 MiB)`, and the retry policy. The provider set contains all active accounts; storage looks up the account of each part.

7. **storage → db.** A `DownloadJournal` starts in `Planned` and is saved through `JournalStore`. The database adapter persists upload, delete and migration journals only; a download journal is dropped on save and never listed. The state machine therefore runs in memory.

8. **storage → provider-api (provider-gdrive).** Every part is `stat`ed before any byte is read. `verify_part_metadata` compares the provider's size, its checksum, when the record has one, and its modification time with the `PartRecord`. A mismatch goes to the flag path. On success the journal moves to `PartsChecked`.

9. **storage → provider-api.** The journal moves to `Streaming`. A decoder is created: a plain decoder that enforces `plaintext_size`, or a `ContainerDecoder` that authenticates the 57-byte header and each segment. Progress switches to `Downloading`.

10. **storage → provider-api.** For each part in order, `open_download` opens the object without a range. Each `read_chunk` returns stored bytes. The bytes update a BLAKE3 hasher for the part and are pushed through the decoder; decoded plaintext is written to the sink. No plaintext is buffered for the whole file.

11. **storage → storage.** At the end of a part, the bytes read must equal `PartRecord::byte_length`, otherwise the file is flagged with `DownloadShort`. The part's BLAKE3 hash is compared with `PartRecord::app_hash` when that field is present; the upload path always fills it.

12. **storage → crypto.** `decoder.finish()` must authenticate the final segment and produce exactly `plaintext_size` bytes. A wrong key, a wrong tag, a broken binding or a truncated segment fails here.

13. **storage → db.** The journal moves to `Verified`, then `Done`. The summary carries `plaintext_len` and no flag.

14. **app → ports (filesystem) and protocol.** Without a flag, the app calls `finish()` on the sink and renames the temporary file to `destination`. It returns `DownloadCompleted { file_id, bytes_written }`. With a flag, it removes the temporary file, commits `NodeStatus::Flagged` and returns `app.file.flagged`.

15. **protocol → ui-nsh.** On success the UI shows nothing and the file is at the chosen path; on failure it shows the catalog message. Success writes no vault revision.

`Command::DownloadFile` always passes `range: None`. The storage window path and provider range reads are not reached by this command. `crates/provider-gdrive/src/range.rs` parses the `308` response of an upload session; it is not a read-range parser.

```mermaid
flowchart LR
    A["Planned: journal is in memory only"] -->|"all parts stat and metadata match"| B["PartsChecked"]
    B -->|"decoder created"| C["Streaming"]
    C -->|"lengths, app hashes, decoder.finish"| D["Verified"]
    D -->|"summary"| E["Done"]
    B -->|"metadata mismatch"| F["Flagged"]
    C -->|"short part, app hash or decode failure"| F
```

### Provider checksum and app hash

The download path checks the two hashes at different moments.

| Check | Source | Compared with | When |
| --- | --- | --- | --- |
| Provider checksum | `ObjectInfo.checksum` from `stat` | `PartRecord::provider_hash` | Before any byte is read. If the record has a hash, the provider must return one and it must match. |
| Part app hash | BLAKE3 computed while reading | `PartRecord::app_hash` | At the end of each part. |
| Node app hash | `NodeRecord::app_hash` | Not read by the download path | Never checked here. |

A provider modification time that differs from `PartRecord::provider_modified_at` also flags the file, even when size and checksum match.

Storage reason to protocol `FlagReason`:

| Storage `FlagReason` | Protocol `FlagReason` |
| --- | --- |
| `MetadataMismatch` | `ProviderModified` |
| `ProviderSizeMismatch` | `ProviderSizeMismatch` |
| `ChecksumMismatch` | `ProviderChecksumMismatch` |
| `AppHashMismatch` | `AppChecksumMismatch` |
| `ObjectMissing` | `ProviderObjectMissing` |
| `DownloadShort` | `ProviderSizeMismatch` |
| `DecodeFailed` | `AuthenticationFailed` |

## Sequence diagram

The diagram shows the whole-file path: metadata pass, streaming, verification, and the integrity branch that flags the node.

```mermaid
sequenceDiagram
    participant UI as ui-cli
    participant Core as app
    participant DB as db
    participant Storage as storage
    participant Provider as provider-gdrive

    UI->>Core: Command::DownloadFile
    Core->>DB: load node and PartRecords
    Core->>Storage: download_to (sink on .unifs-part)
    loop each part
        Storage->>Provider: stat(provider_object_id)
        Provider-->>Storage: ObjectInfo with size, MD5, modified time
        Storage->>Storage: verify_part_metadata
        Storage->>Provider: open_download and read chunks
        Provider-->>Storage: stored bytes
        Storage->>Storage: BLAKE3 and decrypt
        alt metadata, app hash or decrypt mismatch
            Storage->>DB: journal Flagged
            Storage-->>Core: DownloadSummary with flagged reason
            Core->>DB: NodeUpdated (Flagged)
            Core-->>UI: Failed app.file.flagged
        end
    end
    Storage-->>Core: plaintext_len, no flag
    alt cancel flag was set
        Core-->>UI: Failed app.operation.cancelled
    else
        Core-->>UI: DownloadCompleted
    end
```

## Failure paths

| Failure | What happens | What the user sees |
| --- | --- | --- |
| Node missing, not a file, or still `Pending` or `Deleting` (`app.file.not_found`, `app.node.not_file`) | Nothing is opened and nothing is written. | Notice with the catalog message; operation `Failed`. |
| Temporary file cannot be created, written or renamed (`app.file.write`) | The write fails through `LocalSink` or the rename fails. The temporary file is removed when it exists. | Notice with the file-write message; operation `Failed`. |
| Provider `stat`, `open_download` or `read_chunk` fails after retries (`provider.download.not_found`, `provider.transient`, `provider.rate_limited`, `provider.auth.expired`) | Transient and rate-limited errors are retried up to `transport.max_retries`. A quota error with a retry-after waits; without one it fails at once. Auth expiry fails at once. The temporary file is removed. The node is unchanged and not flagged. | Notice with the provider code's message; operation `Failed`. |
| A provider object is gone at the pre-download `stat` | The journal moves to `Flagged`, `GlobalEvent::FileFlagged` is broadcast, and `NodeUpdated` sets the node to `Flagged` with `ObjectMissing`, reported as `ProviderObjectMissing`. | `app.file.flagged` message; the node status is `Flagged`. |
| A provider object is gone at `open_download` or `read_chunk` | The command fails with `provider.download.not_found`. The node is not flagged. | Notice with the provider namespace message; operation `Failed`. |
| Metadata mismatch at `stat`: size, provider checksum or modification time | The journal moves to `Flagged`, `GlobalEvent::FileFlagged` is broadcast, the temporary file is removed, and `NodeUpdated` sets the node to `Flagged`. The provider object is not deleted. | `app.file.flagged` message; the node status is `Flagged` and the reason appears in the Flagged files summary. |
| App hash mismatch while reading | Same flag path with `AppHashMismatch`, reported to the UI as `AppChecksumMismatch`. | Same flagged outcome. |
| A part ends early | Same flag path with `DownloadShort`, reported as `ProviderSizeMismatch`. | Same flagged outcome. |
| Decryption, binding or segment failure | Same flag path with `DecodeFailed`, reported as `AuthenticationFailed`. | Same flagged outcome. |
| Cancel (`app.operation.cancelled`) | `CancelOperation` sets the operation flag and state. Provider reads are not interrupted, because each `read_chunk` receives a fresh flag; the operation flag is read only at command start and before a retry. A download already inside a read may finish, write and rename its file. | Notice `The operation was cancelled.`; operation `Cancelled`. |
| Committing `NodeStatus::Flagged` fails | The temporary file is already removed. The command fails with the database or sync error, and the projection may still show the old status. | Notice with the database or sync message; operation `Failed`. |

A flagged file keeps its parts and its provider objects. Only the node status changes, and the flag reason is kept in memory for the session. The catalog reports the file as flagged until it is repaired, and re-uploading it is the repair.

```mermaid
flowchart TD
    A["Download failure"] --> B{"Kind"}
    B -->|"node missing, not a file, Pending or Deleting"| C["Nothing opened or written"]
    B -->|"local write or rename"| D["Temporary file removed"]
    B -->|"provider stat, open or read"| E["Retries; temp removed; node unchanged, not flagged"]
    B -->|"metadata, app hash, short part or decode"| F["Flag path: temp removed; node Flagged; parts kept"]
    B -->|"cancel"| G["Flag read at start and before retry; a read may finish"]
    B -->|"Flagged commit"| H["Temp gone; projection may show the old status"]
```

## Links

Concepts: [File encryption](../concepts/file-encryption.md), [Integrity verification](../concepts/integrity.md), [Placement and splitting](../concepts/placement.md), [Provider abstraction](../concepts/provider-abstraction.md), [Transport, retries and quota](../concepts/transport.md), [Operation journals](../concepts/operation-journals.md), [Local projection](../concepts/local-projection.md), [UI and core message bus](../concepts/ui-bus.md).

Crates: [app](../crates/app.md), [storage](../crates/storage.md), [crypto](../crates/crypto.md), [provider-api](../crates/provider-api.md), [provider-gdrive](../crates/provider-gdrive.md), [db](../crates/db.md), [protocol](../crates/protocol.md), [ui-nsh](../crates/ui-nsh.md), [types](../crates/types.md).

Rustdoc: [`download_to`](../api/storage/fn.download_to.html), [`verify_part_metadata`](../api/storage/fn.verify_part_metadata.html), [`plan_download_ranges`](../api/storage/fn.plan_download_ranges.html), [`DownloadJournal`](../api/storage/struct.DownloadJournal.html), [`DownloadSummary`](../api/storage/struct.DownloadSummary.html), [`FlagReason`](../api/storage/enum.FlagReason.html), [`ContainerDecoder`](../api/crypto/struct.ContainerDecoder.html), [`read_plaintext_range_stored`](../api/crypto/fn.read_plaintext_range_stored.html), [`DownloadBody`](../api/provider_api/trait.DownloadBody.html), [`ObjectInfo`](../api/provider_api/struct.ObjectInfo.html), [`ByteRange`](../api/provider_api/struct.ByteRange.html), [`FileFlagged`](../api/protocol/struct.FileFlagged.html), [`PartRecord`](../api/types/struct.PartRecord.html), [`NodeStatus`](../api/types/enum.NodeStatus.html).

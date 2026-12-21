# Upload

Upload turns local files into vault nodes, provider objects and part records. One command carries a batch; each file is created, stored and committed in order.

## Trigger

The Drive page toolbar has an **Upload** button. It opens the OS file picker (`OpenDialog::files().multiple(true)` through `pick_paths` from `nsh_core`) and submits `Command::UploadFiles { parent_id, paths, encryption }` with a new `RequestId` for the picked paths.

The command carries an optional per-command encryption override. The shipped clients send `None`, so the vault default applies to every file in the batch; no desktop control offers the override.

Cancel in the picker submits nothing. Any core client can submit the same command.

```mermaid
flowchart TD
    A["Drive toolbar: Upload"] --> B["OS file picker, multiple"]
    B -->|"Cancel"| C["Nothing submitted"]
    B -->|"Paths picked"| D["Command::UploadFiles with parent_id, paths, encryption"]
    D --> E["New RequestId"]
    E --> F["Shipped clients send encryption None: vault default"]
```

## Steps

1. **client → protocol.** The client wraps `Command::UploadFiles` in a `CommandEnvelope` with a new `RequestId` and listens on the request event stream. The core answers `RequestEvent::Accepted` before doing work.

2. **protocol → app.** `dispatch::run_command` registers the operation and calls `commands::execute`, which routes to `files::upload_files`. That function requires an unlocked session and an existing parent folder.

3. **app → ports and media.** The app reads the file size and up to `transport.piece_size` bytes as a prefix. The MIME type comes from the file name (extension only) and is `application/octet-stream` when unknown; the `media` probe and thumbnail rendering use the prefix. A failed media probe or thumbnail render just leaves that data absent.

4. **app → vfs.** `Tree::create_file` builds a `NodeRecord` with `NodeStatus::Pending`, the plaintext size, the chosen mode, the File Key version and the parent, and returns `VaultOp::NodeCreated`. Name validation, a non-folder parent and a duplicate sibling name fail in this command before or at this call.

5. **app → vault → provider-api → db.** `commit_ops` encodes a change record, uploads it to the Master account's vault location, resolves the revision race and applies it to the SQLite projection. The projection now holds the Pending node. This is the first vault revision for the file.

6. **app → crypto.** For `Encrypted`, `derive_file_key(File Key, node_id, key_version)` produces the per-file key. `Plain` files use no key. The app builds an `ObjectProfile` with the file id, key version, mode, `container.segment_size` and plaintext size.

7. **app → storage.** `account_spaces` reads each active account's quota, reserved bytes and headroom. `upload_stream` receives the profile, the key, the already-read prefix plus the open read handle as a `PlaintextSource`, the `UploadPorts` and the provider set.

8. **storage → placement.** `ContainerTransform::stored_size` gives the stored size: plaintext size for `Plain`, header plus segments and tags for `Encrypted`. `plan_placement` produces the parts, and `validate_part_plans` checks that they tile the stored object. A placement failure happens before any journal row exists.

9. **storage → db.** `UploadJournal::start` saves the journal as `Planned`. The `Reserve` event moves it to `Reserved`, and `reserve_plan` writes one reservation per account. No file bytes have moved yet.

10. **storage → provider-api (provider-gdrive).** For each part in plan order: check cancellation, `ensure_location(Data)`, a random 16-byte object name, and `begin_upload`. The `BeginPart` event records the token and moves the journal to `Uploading`. `send_piece` sends aligned pieces; each confirmed piece is saved as `PieceSent` with its `confirmed_offset`, and the cancel flag is checked before every piece. `finish` returns `ObjectInfo`, and `PartFinished` journals the provider object id, provider checksum, app hash and modification time before `verify_uploaded_part` checks size and provider checksum. A part that fails verification is therefore already journaled and can be rolled back.

11. **storage → app.** After the last part the object-wide BLAKE3 hash is finalised, the journal reaches `PartsVerified`, and the commit sink receives `StorageChange::Upload`. In the app this sink only captures the change; storage returns an `UploadOutcome` with the parts, stored size and app hash.

12. **app → vault → provider-api → db.** `commit_ops_for_upload` first moves the journal to `VaultCommitInFlight` and stores the change-record name. It then uploads a change record containing `PartsSet`, `NodeUpdated { stored_size_bytes, app_hash, status: Complete }` and an optional `ThumbnailSet`. The node's `provider_hash` is set only when the file has exactly one part. The record is applied to the projection.

13. **app → storage → db.** `finish_upload` moves the journal to `VaultCommitted`, releases the reservations and moves it to `Complete`. The database adapter then deletes the journal row.

14. **app → protocol → ui-nsh.** `CommandResult::UploadCompleted { files }` makes the Drive page reload the current folder. Progress and the operation row come from the bus events.

```mermaid
flowchart LR
    A["Planned"] -->|"Reserve; reserve_plan"| B["Reserved"]
    B -->|"BeginPart"| C["Uploading"]
    C -->|"PieceSent per piece"| C
    C -->|"PartFinished for every part"| D["PartsVerified"]
    D -->|"VaultCommitStarted"| E["VaultCommitInFlight"]
    E -->|"record applied"| F["VaultCommitted"]
    F -->|"Finish; release reservations"| G["Complete"]
    B -->|"failure"| H["RolledBack"]
    C -->|"failure"| H
    D -->|"failure"| H
    E -->|"failure"| H
```

### Part, piece and reservation

| Term | Meaning in this flow |
| --- | --- |
| Part | One contiguous stored byte range on one account, stored as one provider object with one upload session. |
| Piece | The bytes of one `send_piece` call. It is at most `transport.piece_size`, rounded down to the provider's piece alignment; the final piece of a part may be shorter. |
| Reservation | Bytes this operation has promised to an account. It is visible to later placement runs until the vault commit finishes or the upload rolls back. |

Parts are sequential. So are pieces inside a part. The journal records one confirmed piece at a time, and parts run one at a time, which limits throughput for a single file.

After a failed piece the pipeline asks the session for `confirmed_offset()` and continues from there; bytes the provider already accepted are not resent. On Drive that offset comes from the `308` response's `Range` header.

### Provider checksum and app hash

The upload path uses two hashes over the same stored bytes, including ciphertext for an encrypted file.

| Check | Algorithm | Computed by | Used on upload |
| --- | --- | --- | --- |
| Provider checksum | MD5 on Google Drive | Provider, compared with an MD5 the app computes locally | After `finish`, `verify_uploaded_part` rejects a different size or checksum. A provider that returns no checksum passes the checksum check. |
| Part app hash | BLAKE3 | App | Recorded in `PartRecord::app_hash`. Never compared during upload. |
| Node app hash | BLAKE3 | App | Recorded on the node. Never compared during upload. |

The provider checksum proves what the provider received. The app hash is independent of the provider and is checked later, on download. The node-level app hash is not checked by the download path.

## Sequence diagram

The diagram shows one file, with placement failure and provider or verification failure branching to rollback.

```mermaid
sequenceDiagram
    participant UI as ui-cli
    participant Core as app
    participant DB as db
    participant Storage as storage
    participant Provider as provider-gdrive
    participant Vault as vault

    UI->>Core: Command::UploadFiles
    Core->>DB: VaultOp::NodeCreated (Pending)
    Core->>Storage: upload_stream
    Storage->>Storage: plan_placement(stored_size)
    alt no account has room
        Storage-->>Core: storage.placement.insufficient_space
        Core-->>UI: Failed (pending node deleted)
    else room
        Storage->>DB: journal Reserved and reservations
        loop each part
            Storage->>Provider: begin_upload, send_piece, finish
            Provider-->>Storage: ObjectInfo with size and MD5
            Storage->>Storage: verify_uploaded_part
            alt provider error, checksum mismatch or cancel
                Storage->>DB: abort session, delete parts, release reservations, journal RolledBack
                Storage-->>Core: storage error
                Core-->>UI: Failed (pending node deleted)
            end
        end
        Storage-->>Core: parts, stored_size, app_hash
        Core->>Vault: change record with PartsSet
        Core->>DB: journal Complete
        Core-->>UI: UploadCompleted
    end
```

## Failure paths

| Failure | What is rolled back or kept | What the user sees |
| --- | --- | --- |
| Local size or prefix read fails before the node (`app.file.read`) | No node exists yet. A source read that fails later, during the upload, is reported as the same error and follows the provider-failure rollback. | Notice with the catalog message; operation `Failed`. |
| Parent missing, parent not a folder, invalid or duplicate name (`app.node.not_found`, `vfs.parent.not_folder`, `vfs.name.invalid`, `vfs.name.duplicate`) | No node is created. | Notice; operation `Failed`; the picked paths are gone, so choose Upload again to retry. |
| First vault commit fails (sync, vault, provider or database code) | No node is in the projection and no file part object exists. | Notice; operation `Failed`. |
| Placement fails (`storage.placement.insufficient_space`) | No part and no journal at that point. The Pending node is deleted by a second vault commit. No reservation is written. | Notice with the storage message; operation `Failed`. |
| Provider fails after retries (`provider.quota_exceeded`, `provider.daily_limit`, `provider.rate_limited`, `provider.auth.expired`, `provider.transient`) | Unfinished upload sessions are aborted, every journaled part is deleted from its provider with retries (a not-found answer counts as success), the reservations are released, and only then the journal moves to `RolledBack`. The app then deletes the Pending node. If cleanup fails after retries, the journal stays recoverable and the cleanup error is logged. | Notice with the provider code's message; operation `Failed`. |
| Size or provider checksum mismatch (`storage.verify.provider_size`, `storage.verify.checksum`) | Same rollback as a provider failure. The object is journaled before verification, so rollback deletes it too. | Notice with the storage message; operation `Failed`. The file is not marked `Flagged`; flagging belongs to download. |
| Vault commit is absent (`resolve_upload_commit` returns `Absent`) | The uploaded parts stay on their providers for the orphan scan, which collects them after `orphan.safety_window`; the journal is rolled back and the reservations are released. A record that becomes visible after the failure therefore still has its parts. The Pending node is **not** deleted in this branch. Only recovery for a pending journal deletes it, and this journal is already applied. | Notice with the original sync or provider error; operation `Failed`. |
| Commit resolution itself fails | `resolve_upload_commit` returns the provider or database error. The journal stays in `VaultCommitInFlight`, the parts and the Pending node stay, and the command fails. Startup recovery later asks again whether the named change record won. | Notice with the resolution error; operation `Failed`. |
| Journal or reservation write fails (`storage.journal.store`, `storage.reservation.store`) | A failure before the pipeline starts aborts with no work to undo. Later failures attempt rollback with the journal state held in memory; the database row may be missing or stale. | Notice with the storage message; operation `Failed`. |
| Cancel (`app.operation.cancelled`) | The flag is checked before each file, part and piece and during retry waits. A cancelled file attempts the rollback: the journal is `RolledBack` when cleanup succeeds and stays recoverable, with the failure logged, when it does not; the Pending node is deleted either way. Earlier files stay complete. | Operation `Cancelled`; the Drive notice shows the cancellation message. |

Provider retries come from `transport.max_retries`. Transient and rate-limited errors are retried; a quota error with a retry-after waits; a quota error without one fails; an expired sign-in fails without retry. On Drive, three consecutive rate-limited uploads spanning 30 minutes escalate to `provider.daily_limit` with a one-hour retry-after.

Rollback cleanup errors are logged, not surfaced as the command result: part deletes are retried, and a failure leaves the journal before `RolledBack` so recovery tries again. The app also warns when the commit that removes the Pending node fails.

A failed command shows the error in the Drive notice and the operation row; there is no upload form to dismiss. Successive files are independent: a failure on file N leaves files 1 to N-1 complete.

```mermaid
flowchart TD
    A["Upload failure"] --> B{"Stage"}
    B -->|"local read"| C["app.file.read; no node or provider rollback"]
    B -->|"parent or name"| D["No node created"]
    B -->|"first vault commit"| E["No node in projection; no part object"]
    B -->|"placement"| F["No journal or reservation; Pending node deleted by second commit"]
    B -->|"provider or checksum"| G["Abort sessions; delete journaled parts with retries; release; journal RolledBack; delete Pending node"]
    B -->|"commit absent"| H["Keep parts for the orphan scan; roll back; Pending node kept"]
    B -->|"commit resolution"| I["Journal stays VaultCommitInFlight; recovery resolves later"]
    B -->|"journal or reservation write"| J["Attempt rollback from memory; row may be stale"]
    B -->|"cancel"| K["Checked per file, part, piece and retry; current file rolls back"]
```

## Links

Concepts: [Placement and splitting](../concepts/placement.md), [File encryption](../concepts/file-encryption.md), [Provider abstraction](../concepts/provider-abstraction.md), [Transport, retries and quota](../concepts/transport.md), [Integrity verification](../concepts/integrity.md), [Operation journals](../concepts/operation-journals.md), [UI and core message bus](../concepts/ui-bus.md).

Crates: [app](../crates/app.md), [storage](../crates/storage.md), [crypto](../crates/crypto.md), [provider-api](../crates/provider-api.md), [provider-gdrive](../crates/provider-gdrive.md), [db](../crates/db.md), [vault](../crates/vault.md), [vfs](../crates/vfs.md), [media](../crates/media.md), [protocol](../crates/protocol.md), [ui-nsh](../crates/ui-nsh.md).

Rustdoc: [`upload_stream`](../api/storage/fn.upload_stream.html), [`plan_placement`](../api/storage/fn.plan_placement.html), [`reserve_plan`](../api/storage/fn.reserve_plan.html), [`UploadJournal`](../api/storage/struct.UploadJournal.html), [`UploadState`](../api/storage/enum.UploadState.html), [`verify_uploaded_part`](../api/storage/fn.verify_uploaded_part.html), [`finish_upload`](../api/storage/fn.finish_upload.html), [`abort_upload`](../api/storage/fn.abort_upload.html), [`ObjectProfile`](../api/storage/struct.ObjectProfile.html), [`ContainerTransform`](../api/storage/struct.ContainerTransform.html), [`ContainerEncoder`](../api/crypto/struct.ContainerEncoder.html), [`derive_file_key`](../api/crypto/fn.derive_file_key.html), [`StorageProvider`](../api/provider_api/trait.StorageProvider.html), [`UploadSession`](../api/provider_api/trait.UploadSession.html), [`ObjectInfo`](../api/provider_api/struct.ObjectInfo.html), [`Command`](../api/protocol/enum.Command.html), [`CommandResult`](../api/protocol/enum.CommandResult.html), [`PartRecord`](../api/types/struct.PartRecord.html), [`NodeRecordPatch`](../api/types/struct.NodeRecordPatch.html).

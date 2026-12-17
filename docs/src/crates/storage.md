# storage

## Purpose

`storage` turns one logical file into parts spread over one or more provider accounts, moves those parts to and from the providers, and records every step in a journal that survives a crash. It owns placement, splitting, the upload and download pipelines, the transform hooks that encrypt and hash stored bytes, verification against provider metadata, reservations, and the journal state machines.

It does not own the vault, the database, provider credentials or the accounts themselves. It reads no configuration file, opens no socket and stores nothing on disk: providers, clock, randomness, journal store, reservation store and commit sink all arrive as ports from the caller ([ports and injection](../concepts/ports-and-injection.md)).

```mermaid
flowchart LR
    subgraph OWN["storage owns"]
        O1["placement and splitting"]
        O2["upload and download pipelines"]
        O3["transform hooks: encrypt, hash"]
        O4["verification against provider metadata"]
        O5["reservations and journal state machines"]
    end
    subgraph IN["arrives as ports"]
        I1["providers"]
        I2["clock, randomness"]
        I3["journal and reservation stores"]
        I4["commit sink"]
    end
    I1 --> O2
    I2 --> O2
    I3 --> O5
    I4 --> O2
```

## Position in the workspace

- Depends on [`types`](types.md) (ids, `PartRecord`, `AppHash`, `ErrorKind`), [`support`](support.md) (`Clock`, `Rng`, `RetryPolicy`, retry decisions), [`provider-api`](provider-api.md) (`StorageProvider`, `ObjectInfo`, `UploadSession`, `ByteRange`) and [`crypto`](crypto.md) (container format, `SecretKey`, stored-byte hashing).
- Direct dependent: [`app`](app.md), which wires the ports (`crates/app/src/storage_adapters/db_ports.rs`) and calls the pipelines from `crates/app/src/files/` and `crates/app/src/migration/`. [`daemon`](daemon.md) reaches it through `app`; [`ui-nsh`](ui-nsh.md) never sees it.
- Test-only dependencies: [`provider-local`](provider-local.md) (mock provider factory), [`testkit`](testkit.md) (manual clock) and `proptest`.
- It is an `ENGINE` crate in `scripts/check-dependency-rules.sh`, so it must not depend on [`provider-gdrive`](provider-gdrive.md) or `provider-local` outside dev-dependencies. It also does not depend on [`vault`](vault.md), [`db`](db.md) or `app`, which keeps the transfer logic testable without a database or a vault.

```mermaid
flowchart LR
    APP["app: file and migration flows"] --> ST["storage"]
    APP --> PORTS["storage_adapters/db_ports"]
    PORTS --> ST
    ST --> PA["provider-api traits"]
    ST --> CR["crypto transform"]
    ST --> SU["support clock, RNG, retry"]
    ST --> TY["types records"]
```

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    crypto --> storage
    provider_api --> storage
    support --> storage
    types --> storage
    storage --> app
    app["app"]
    crypto["crypto"]
    provider_api["provider-api"]
    storage["storage"]
    support["support"]
    types["types"]
```

## Main types and traits

| Name | Rustdoc link | Role |
| --- | --- | --- |
| `Providers` | [struct.Providers.html](../api/storage/struct.Providers.html) | Map from `AccountId` to `&dyn StorageProvider`; a missing account yields `storage.provider.missing`. |
| `AccountSpace` | [struct.AccountSpace.html](../api/storage/struct.AccountSpace.html) | Placement input for one account: status, priority, capacity, reserved bytes, headroom. |
| `AccountCapacity` | [enum.AccountCapacity.html](../api/storage/enum.AccountCapacity.html) | `Known(u64)`, `Unlimited` or `Unknown`; `Unknown` counts as zero free space. |
| `PartPlan` | [struct.PartPlan.html](../api/storage/struct.PartPlan.html) | One planned part: index, stored byte offset, length, target account. |
| `PlacementPlan` | [struct.PlacementPlan.html](../api/storage/struct.PlacementPlan.html) | Stored size plus the ordered parts that cover it. |
| `plan_placement` | [fn.plan_placement.html](../api/storage/fn.plan_placement.html) | Pure placement: fit one account or split across several. |
| `MigrationSegment` | [struct.MigrationSegment.html](../api/storage/struct.MigrationSegment.html) | A slice of an existing part to copy to another account, with both offsets. |
| `plan_migration` / `plan_consolidation` | [fn.plan_migration.html](../api/storage/fn.plan_migration.html), [fn.plan_consolidation.html](../api/storage/fn.plan_consolidation.html) | Plan a move off an account, or a rewrite that reduces the part count. |
| `UploadRequest` / `StreamingUploadRequest` | [struct.UploadRequest.html](../api/storage/struct.UploadRequest.html), [struct.StreamingUploadRequest.html](../api/storage/struct.StreamingUploadRequest.html) | Upload input; the streaming form replaces the plaintext slice with a `PlaintextSource`. |
| `upload` / `upload_stream` | [fn.upload.html](../api/storage/fn.upload.html), [fn.upload_stream.html](../api/storage/fn.upload_stream.html) | Run the upload pipeline to `PartsVerified`. |
| `UploadPorts` | [struct.UploadPorts.html](../api/storage/struct.UploadPorts.html) | Journal, reservations, clock, RNG, hasher, transform, commit sink, progress and retry ports. |
| `UploadOutcome` | [struct.UploadOutcome.html](../api/storage/struct.UploadOutcome.html) | Stored size, object app hash, committed parts and the journal to continue with. |
| `PlaintextSource` | [trait.PlaintextSource.html](../api/storage/trait.PlaintextSource.html) | Pull interface the streaming upload reads plaintext from. |
| `resume_part` | [fn.resume_part.html](../api/storage/fn.resume_part.html) | Reopen one part by token at the provider-confirmed offset and finish it. |
| `DownloadRequest` / `DownloadPorts` | [struct.DownloadRequest.html](../api/storage/struct.DownloadRequest.html), [struct.DownloadPorts.html](../api/storage/struct.DownloadPorts.html) | Download input and its ports, including the flag sink. |
| `download` / `download_to` | [fn.download.html](../api/storage/fn.download.html), [fn.download_to.html](../api/storage/fn.download_to.html) | Full download into memory, or streaming download into a caller sink; `download` returns a `DownloadOutcome`, `download_to` a `DownloadSummary`. |
| `DownloadSummary` | [struct.DownloadSummary.html](../api/storage/struct.DownloadSummary.html) | Written plaintext length, parts and an optional flag reason. |
| `PlaintextSink` | [trait.PlaintextSink.html](../api/storage/trait.PlaintextSink.html) | Push interface the download writes plaintext into; `VecSink` is the in-memory implementation. |
| `CryptoTransform` | [trait.CryptoTransform.html](../api/storage/trait.CryptoTransform.html) | Maps plaintext size and ranges to stored bytes, and builds encoders and decoders. |
| `ObjectProfile` | [struct.ObjectProfile.html](../api/storage/struct.ObjectProfile.html) | Per-file transform input: file id, key version, mode, segment size, plaintext size. |
| `ContainerTransform` | [struct.ContainerTransform.html](../api/storage/struct.ContainerTransform.html) | The `CryptoTransform` built on the `crypto` container format. |
| `HasherFactory` / `StoredHasher` | [trait.HasherFactory.html](../api/storage/trait.HasherFactory.html), [trait.StoredHasher.html](../api/storage/trait.StoredHasher.html) | Object and part hashing over stored bytes; `Blake3HasherFactory` is the production choice. |
| `ObjectEncoder` / `ObjectDecoder` | [trait.ObjectEncoder.html](../api/storage/trait.ObjectEncoder.html), [trait.ObjectDecoder.html](../api/storage/trait.ObjectDecoder.html) | Streaming encode and decode of stored bytes. |
| `verify_uploaded_part` | [fn.verify_uploaded_part.html](../api/storage/fn.verify_uploaded_part.html) | Compare a finished object's size and checksum with what was sent. |
| `verify_part_metadata` | [fn.verify_part_metadata.html](../api/storage/fn.verify_part_metadata.html) | Compare a `PartRecord` with the provider's current size, modification time and, when recorded, checksum. |
| `plan_download_ranges` | [fn.plan_download_ranges.html](../api/storage/fn.plan_download_ranges.html) | Split a stored byte window into per-part provider ranges. |
| `JournalStore` | [trait.JournalStore.html](../api/storage/trait.JournalStore.html) | Save, load, remove and list `JournalRecord`s. |
| `JournalRecord` | [enum.JournalRecord.html](../api/storage/enum.JournalRecord.html) | Tagged journal for one operation; `kind()` reports its `OperationKind` and `after_crash()` its `CrashDecision`. |
| `UploadJournal` / `UploadState` | [struct.UploadJournal.html](../api/storage/struct.UploadJournal.html), [enum.UploadState.html](../api/storage/enum.UploadState.html) | Upload state machine, part table and the events that drive it. |
| `CommitSink` / `StorageChange` | [trait.CommitSink.html](../api/storage/trait.CommitSink.html), [enum.StorageChange.html](../api/storage/enum.StorageChange.html) | The only way storage asks the caller to change the vault or database. |
| `CommittedPart` | [struct.CommittedPart.html](../api/storage/struct.CommittedPart.html) | A finished part with object ids, hashes, provider timestamp and status. |
| `ReservationStore` / `Reservation` | [trait.ReservationStore.html](../api/storage/trait.ReservationStore.html), [struct.Reservation.html](../api/storage/struct.Reservation.html) | Per-transaction, per-account byte reservations. |
| `reserve_plan` / `reconcile_reservations` | [fn.reserve_plan.html](../api/storage/fn.reserve_plan.html), [fn.reconcile_reservations.html](../api/storage/fn.reconcile_reservations.html) | Reserve a plan's bytes, and release rows whose transaction is gone. |
| `DeleteRequest` / `delete_objects` | [struct.DeleteRequest.html](../api/storage/struct.DeleteRequest.html), [fn.delete_objects.html](../api/storage/fn.delete_objects.html) | Delete a file's remote parts, between marking and removing its vault node; `DeleteOutcome` returns the updated journal. |
| `RelocationJournal` | [struct.RelocationJournal.html](../api/storage/struct.RelocationJournal.html) | Migration and consolidation state machine; the driver lives in `app`. |
| `Error` | [enum.Error.html](../api/storage/enum.Error.html) | Every failure with a stable `storage.*` code and an `ErrorKind`. |
| `FlagReason` | [enum.FlagReason.html](../api/storage/enum.FlagReason.html) | Why a downloaded file was flagged instead of returned. |
| `ProgressSink` / `ProgressEvent` | [trait.ProgressSink.html](../api/storage/trait.ProgressSink.html), [struct.ProgressEvent.html](../api/storage/struct.ProgressEvent.html) | Byte progress per phase; `NoProgress` discards it. |
| `OperationId` | [struct.OperationId.html](../api/storage/struct.OperationId.html) | 16 random bytes identifying one transfer; the journal key. |
| `RetryControl` / `plan_retry` | [trait.RetryControl.html](../api/storage/trait.RetryControl.html), [fn.plan_retry.html](../api/storage/fn.plan_retry.html) | Decide a retry and let the caller wait for it. |

The crate also re-exports the `types`, `provider-api` and `support` items its signatures use, so a caller can build a request without naming those crates.

```mermaid
flowchart TD
    subgraph PLAN["Planning"]
        PP["plan_placement / PlacementPlan"]
        PM["plan_migration / plan_consolidation"]
    end
    subgraph XFER["Transfer"]
        UP["upload / upload_stream<br/>UploadPorts, UploadOutcome"]
        DL["download / download_to<br/>DownloadPorts, DownloadSummary"]
        RS["resume_part / delete_objects"]
    end
    subgraph PORTS["Ports and transforms"]
        CT["CryptoTransform / HasherFactory"]
        JS["JournalStore / ReservationStore"]
        CS["CommitSink / ProgressSink / RetryControl"]
    end
    PLAN --> XFER
    PORTS --> XFER
```

## How it works

### Upload

1. `stored_size` comes from `CryptoTransform::stored_size`. For `Encrypted` it is larger than the plaintext because of the container header and per-segment framing.
2. `plan_placement(stored_size, accounts)` produces the parts. `validate_part_plans` then checks that the parts are contiguous and cover the stored size exactly.
3. `UploadJournal::start` records the plan in state `Planned` and the journal is saved.
4. `Reserve` moves it to `Reserved`, `reserve_plan` writes one reservation per account (the sum of that account's parts), and the journal is saved again.
5. For each part in plan order: resolve the provider, call `ensure_location(Data)`, begin an upload session, record name and token with `BeginPart`, then stream the part's stored bytes.
6. Streaming reads one aligned buffer (`min(remaining, aligned_piece_size)`), feeds it to the part hasher, the MD5 hasher and the object hasher, and sends it as pieces. Each confirmed piece updates `confirmed_offset` and saves the journal.
7. `session.finish()` returns `ObjectInfo`. `verify_uploaded_part` checks the size and, when the provider reports a checksum, compares it with the MD5 of the bytes sent. `PartFinished` records the object id, hashes and provider timestamp.
8. After the last part the feed must be exhausted, the object app hash is finalised over all stored bytes, `PartsVerified` is applied, and `CommitSink::commit(StorageChange::Upload { .. })` hands the result to the caller.
9. The pipeline returns at `PartsVerified`. The caller calls `begin_vault_commit` with the commit record, applies its own vault commit, then calls `finish_upload`, which applies `VaultCommitted`, releases the reservations and applies `Finish` (`Complete`).
10. If anything fails inside the pipeline while the state is `Planned`..`PartsVerified`, `rollback_upload` deletes the objects recorded so far, releases the reservations, applies `Rollback` and saves `RolledBack`.

The diagram shows the upload success path and the journal state written at each step.

```mermaid
flowchart TD
    A["CryptoTransform::stored_size<br/>CryptoTransform::encoder"] --> B["plan_placement<br/>PlacementPlan"]
    B --> C["UploadJournal::start<br/>Planned"]
    C --> D["UploadEvent::Reserve<br/>reserve_plan<br/>Reserved"]
    D --> E["begin_upload<br/>UploadEvent::BeginPart<br/>Uploading"]
    E --> F["EncodedFeed<br/>ObjectEncoder::push + UploadSession::send_piece<br/>PieceSent, Uploading"]
    F -->|"next piece"| F
    F --> G["session.finish<br/>verify_uploaded_part"]
    G --> H["UploadEvent::PartFinished<br/>Uploading"]
    H -->|"next part"| E
    H -->|"last part"| I["UploadEvent::PartsVerified<br/>PartsVerified"]
    I --> J["CommitSink::commit<br/>StorageChange::Upload"]
    J --> K["begin_vault_commit<br/>finish_upload<br/>VaultCommitInFlight, Complete"]
```

### Resume an interrupted part

`resume_part` reopens the session with the persisted token, reads the provider's confirmed offset, rejects it when it is outside `persisted_offset..=part.byte_length`, skips that many bytes of the supplied stored bytes, streams the rest, finishes the object, re-verifies size and MD5, and returns a `FinishedPart` with a fresh app hash. The caller records the result in the journal.

### Download

```mermaid
flowchart TD
    A["DownloadRequest, DownloadPorts"] --> B["validate_part_records, validate_chunk_size"]
    B --> C["DownloadJournal start: Planned"]
    C --> D["stat each part, compare with PartRecord"]
    D -->|mismatch| F["Mismatch reason: Flagged"]
    D -->|ok| E["PartsChecked"]
    E --> G{"range requested?"}
    G -->|yes| W["window path: header prefix, plan_download_ranges, decode_range"]
    G -->|no| S["stream: open each part, hash, decode, write to sink"]
```

1. `validate_part_records` and `validate_chunk_size` reject a bad layout or chunk size before any network call.
2. `DownloadJournal::start` records `Planned`; the journal is saved.
3. Every part is `stat`ed and compared with its record. Size and provider modification time must match, and so must the provider checksum when the record has one. A mismatch goes through the flag path, not the error path.
4. `PartsChecked` is applied. A range request goes to the window path; anything else streams.
5. The full path builds a decoder, opens each part, reads chunks, updates a per-part hasher, pushes chunks through the decoder, writes decoded bytes to the sink, and reports progress over stored bytes.
6. At the end of a part, the read length must equal `part.byte_length`, and the part app hash is compared with `PartRecord::app_hash` when that field is present. The checks are described in [integrity verification](../concepts/integrity.md).
7. `decoder.finish()` yields the trailing plaintext, which is written last. Then `Verified` and `Finish` are applied and the summary is returned.

### Range download

`CryptoTransform::stored_range` maps the requested plaintext range to the stored segment region that covers it. The window path fetches the container header prefix separately for encrypted files, fetches only the covering ranges (`plan_download_ranges` clips each part), and calls `decode_range`, which authenticates the covering segments. No part hash is checked on this path.

### Flag path

On the whole-object path, a verification or decode failure applies `Mismatch { reason }` (state `Flagged`), saves the journal, calls the flag sink, emits `ProgressPhase::Flagged`, and returns `Ok` with `flagged = Some(reason)` and `plaintext_len = 0`. A short read on the range path returns `DownloadShort` instead. Provider errors and layout errors still return `Err`.

### Delete

```mermaid
flowchart TD
    A["delete_objects"] --> B["save Planned"]
    B --> C["Marked: commit DeleteMarked"]
    C --> D["delete each object, not_found counts as success"]
    D --> E["PartsDeleted: commit DeleteRemoved"]
    E --> F["NodeRemoved"]
    F --> G["emit Done"]
    G --> H["finish_delete: Finish"]
```

`delete_objects` saves `Planned`, applies `Marked` and commits `DeleteMarked` so the node is hidden first. It then deletes each object, treating `provider.delete.not_found` as success, applies `PartsDeleted`, commits `DeleteRemoved`, applies `NodeRemoved` and emits `Done`. `finish_delete` applies `Finish` when the caller is ready. `resume_delete` reloads a persisted journal and continues from its state.

### Journal and crash decisions

Each journal is a `(state, event) -> effect` match with no side effects. An event that does not fit the current state returns `storage.journal.invalid_transition` with both state and event tokens. `after_crash` maps a persisted state to `RollBack`, `RollForward`, `Resume` or `Nothing`; `resume` returns the effect that should run next.

```mermaid
flowchart LR
    A["persisted state"] --> B{"after_crash"}
    B -->|RollBack| C["discard the operation"]
    B -->|RollForward| D["finish the committed step"]
    B -->|Resume| E["resume returns the next effect"]
    B -->|Nothing| F["no action"]
```

The recovery model is described in [operation journals](../concepts/operation-journals.md).

## Key design decisions

- **Placement is a pure function of numbers.** `plan_placement` takes only the stored size and `AccountSpace` values, so it can be property-tested and does not need a provider or a clock. Free space is capacity minus reserved minus headroom, saturating. The rules are described in [placement](../concepts/placement.md).
- **Best fit first, split only as a last resort.** If one account can hold the whole object, the smallest such account gets one part. Otherwise parts are allocated from the account with the most free space downwards. Ties go to lower priority, then lower account id, which makes the plan deterministic.
- **Placement happens on stored bytes.** Encryption overhead is placed and reserved like any other byte, so quotas reflect what the provider will actually hold.
- **One provider object per part.** A part is never continued into a second object, which keeps a part's checksum, timestamp and app hash unambiguous.
- **Encryption and hashing are ports.** `CryptoTransform` and `HasherFactory` hide the container format and hash function; the pipelines only move bytes and compare hashes. Storage passes `SecretKey` values through and never derives or keeps them. The format itself is described in [file encryption](../concepts/file-encryption.md).
- **The journal is written after every confirmed piece.** The extra writes buy a resume point: `confirmed_offset` tells the next attempt where the provider stopped.
- **The vault commit is a separate step.** Upload stops at `PartsVerified`, and storage has no vault dependency. The caller commits the vault, then finalises the journal. Reservations are released only after that commit.
- **Retries go through a port.** `plan_retry` asks `support` for a decision and then calls `RetryControl::before_retry`, which owns the sleep or the cancellation check. Storage never sleeps and never cancels silently.
- **Integrity mismatches flag; other failures error.** A file whose metadata or content does not match is a data problem the caller records and reports, so it becomes `FlagReason`. Provider, source and sink failures stay errors.
- **Commits are the only mutation channel.** `StorageChange` is the complete list of things storage wants persisted, so a caller can apply them transactionally next to its own vault write.

```mermaid
flowchart LR
    D1["placement is pure numbers"] --> P1["property-testable, no provider or clock"]
    D2["best fit first, split last"] --> P2["deterministic plan with tie-breaks"]
    D3["placement on stored bytes"] --> P3["quotas reflect provider holdings"]
    D4["journal after every piece"] --> P4["resume from confirmed_offset"]
    D5["vault commit separate"] --> P5["no vault dependency, reservations held until commit"]
    D6["commits are the only mutation channel"] --> P6["caller applies them transactionally"]
```

## Errors

`storage::Error` has one variant per stable code. Codes group by area: `storage.placement.*`, `storage.plan.invalid_layout`, `storage.journal.*`, `storage.reservation.*`, `storage.provider.missing`, `storage.commit.failed`, `storage.crypto.*`, `storage.verify.*` and `storage.transfer.*`. Provider, crypto and support failures are wrapped in `Provider`, `Crypto` and `Support`, and keep their own code and kind.

Kinds decide handling ([error model](../concepts/error-model.md)):

| Kind | Variants | Caller behaviour |
| --- | --- | --- |
| `QuotaExceeded` | `InsufficientSpace` | Report the required and available bytes; ask the user to free space or add an account. |
| `Integrity` | `InvalidLayout`, `ProviderSizeMismatch`, `ChecksumMismatch`, `AppHashMismatch`, `MetadataMismatch`, `DownloadShort` | Treat the data as suspect; whole-object downloads flag mismatches, while a range short read returns `DownloadShort`. |
| `Bug` | `PlacementOverflow`, `InvalidTransition`, `JournalStore`, `ReservationStore`, `ReservationOverflow`, `MissingProvider`, `CommitFailed`, `MissingKey`, `StoredSizeMismatch`, `PieceRule`, `OffsetMismatch`, `UploadIncomplete` | An invariant, wiring or store problem; do not retry blindly. |
| `NotFound` | `JournalMissing` | The resume target is gone. |
| `Transient` | `SourceFailed`, `SinkFailed` | Local I/O failed; retry is possible. |
| inherited | `Provider`, `Crypto`, `Support` | Delegated kind; `retry_after_ms` is forwarded from provider errors only. |

```mermaid
flowchart LR
    K["error kind"] --> Q["QuotaExceeded"]
    K --> I["Integrity"]
    K --> B["Bug"]
    K --> N["NotFound"]
    K --> T["Transient"]
    K --> RL["RateLimited"]
    K --> AU["AuthExpired / UserActionRequired"]
    Q --> R["retry below the attempt limit"]
    T --> R
    RL --> R
    I --> F["fail"]
    B --> F
    N --> F
    AU --> S["surface to the caller"]
```

`decide_retry` maps the kind to `RetryAction` using `RetryPolicy` and jitter; `plan_retry` also invokes the retry port. `Transient`, `RateLimited` and `QuotaExceeded` (with an advertised retry-after) can retry below the attempt limit; `AuthExpired` and `UserActionRequired` surface to the caller; `NotFound`, `Integrity`, `Conflict` and `Bug` fail.

## Configuration and features

The crate has no Cargo features. Everything tunable is a field on a request or a port:

- `UploadRequest::piece_size` and `DownloadRequest::chunk_size`. `app` fills both from `transport.piece_size` (default 8 MiB) and clamps the download chunk to 16 MiB (`crates/app/src/files/download.rs:19`). `provider_api::validate_chunk_size` rejects zero.
- `UploadRequest::retry_policy`, `DownloadRequest::retry_policy` and `DeleteRequest::retry_policy`: `RetryPolicy::from(&AppConfig)`, read from `transport.max_retries`, `transport.backoff_base` and `transport.backoff_cap`.
- `ObjectProfile::segment_size` (`container.segment_size`, default 1 MiB) and `ObjectProfile::plaintext_size`, which together fix the stored size for encrypted files.
- `AccountSpace::priority`, `reserved_bytes` and `headroom_bytes` come from the caller's account bookkeeping.
- `capabilities().piece_alignment` comes from the provider per part and bounds the effective piece size: a piece size below the alignment yields `storage.transfer.piece_rule`.

There are no hard-coded transfer sizes, retry counts or timeouts in the crate. The only size taken directly from another crate's constant is `crypto::CONTAINER_HEADER_LEN` in `crates/storage/src/download/window.rs`, which sizes the header prefix of a range read.

```mermaid
flowchart LR
    AC["AppConfig"] --> TP["transport.piece_size<br/>default 8 MiB"]
    AC --> TR["retry policy: max_retries,<br/>backoff_base, backoff_cap"]
    AC --> SS["container.segment_size<br/>default 1 MiB"]
    TP --> UR["UploadRequest::piece_size"]
    TP --> DC["DownloadRequest::chunk_size<br/>clamped to 16 MiB"]
    TR --> RP["request retry_policy"]
    SS --> OP["ObjectProfile::segment_size"]
    AL["provider capabilities<br/>piece_alignment"] --> UR
```

## Testing

The crate is tested by integration tests in `crates/storage/tests/`. Unit-sized behaviour, placement, reservations, journals and verification each have their own file; the end-to-end flows live under `crates/storage/tests/pipeline/`.

Helpers come from `crates/storage/tests/common/mod.rs`:

- `MemoryJournal`, `MemoryReservations`, `RecordingCommit`, `RecordingProgress`, `RecordingFlags` and `RecordingRetry` implement the ports in memory and record what they were asked to do. `MemoryJournal::failing_after` injects journal write failures.
- `TestClock` wraps `testkit::build_manual_clock`; `TestRng` is a local SplitMix64 generator, so transfers are deterministic.
- `authorize` and `factory` build a `provider-local` mock provider with a chosen piece alignment and quota; `arm_fail_after_upload` makes a piece send fail.
- `block_on` polls a future once and panics if it is pending. The mock provider's futures are immediately ready, so no executor is needed.

Coverage by area: `placement.rs` fixes best-fit, tie-breaks, split order, migration and consolidation; `placement_properties.rs` uses `proptest` to assert that parts cover the size, respect free space, and that a split only happens when no account fits. `journal.rs` walks every state, rejects skipped and repeated events, and pins `after_crash` and `resume` per state. `pipeline/` uploads and downloads plain and encrypted files, exercises range reads, forces a partial piece failure and a failing commit, and resumes a part from its confirmed offset. `streaming.rs` checks that a chunked source produces the same object as a buffered upload and that the sink and source are read and written in bounded chunks. `error_catalog.rs` asserts the code and kind of every variant.

```mermaid
flowchart TD
    T["cargo nextest run -p storage"] --> U["unit-sized areas<br/>placement, reservations, journals, verification"]
    T --> P["pipeline/ end-to-end<br/>upload, download, range, failures, resume"]
    T --> X["streaming, error_catalog, placement_properties"]
    H["tests/common: MemoryJournal, RecordingCommit,<br/>TestClock, provider-local mock"] --> P
```

Run them with:

```sh
cargo nextest run -p storage
```

## Gotchas

- **An upload is not finished when it returns.** The state is `PartsVerified`. The caller must run `begin_vault_commit`, commit the vault, then `finish_upload`; reservations stay held until then. `crates/storage/src/upload/orchestration.rs:174` only commits `StorageChange::Upload`.
- **`abort_upload` does not delete remote objects.** It applies `Rollback` and releases reservations (`crates/storage/src/upload/control.rs:50`). The internal failure path `rollback_upload` does delete them (`crates/storage/src/upload/pieces.rs:169`). `app` deletes orphan parts itself before calling `abort_upload`.
- **Rollback swallows its own failures.** Deletion, release and save errors in `rollback_upload` are discarded, so a `RolledBack` journal does not prove the objects are gone.
- **Resume needs the stored bytes, not the plaintext.** `resume_part` takes `part_bytes`, computes the MD5 over all of them, and streams only from the confirmed offset. It does not write the part's app hash back into the journal.
- **Parts run one at a time in plan order.** The journal's `BeginPart` rejects any part other than the next unfinished one, so the pipeline cannot upload parts concurrently.
- **`piece_size` is a streaming granularity, not a part size.** Part sizes come from account free space. A piece size smaller than the provider alignment fails with `PieceRule` instead of being rounded up.
- **Upload checksum verification depends on the provider.** `verify_uploaded_part` compares checksums only when the provider reports one; it always compares the size.
- **Download checks the app hash only when the record has one.** `PartRecord::app_hash` is optional; `crates/storage/src/download/mod.rs:283` skips the comparison when it is `None`.
- **A flagged download is `Ok`.** `download` returns empty plaintext and `flagged: Some(reason)`; callers must check the flag before using the bytes.
- **Range reads skip part hashes.** The window path decodes and authenticates container segments but never computes a per-part app hash.
- **A range must be non-empty and inside the plaintext.** `DownloadRequest::range` with `max_len == 0` or an end past `plaintext_size` returns `InvalidLayout`; the flag path is not used for a request that is wrong by construction.
- **Unknown capacity is zero free space.** `AccountCapacity::Unknown` makes an account unusable for placement rather than an unbounded target; `Unlimited` is `u64::MAX`.
- **Duplicate account ids report `PlacementOverflow`.** `ordered_active` rejects a repeated `AccountId` with that code (`crates/storage/src/placement.rs:98`), which reads like an arithmetic overflow.
- **The journal grows with every piece.** Piece-level durability means one journal save per confirmed piece; large files produce many writes.
- **Relocation is only planned here.** `RelocationJournal`, `plan_migration`, `plan_consolidation` and the `Relocation*` change variants are in place, but the driver is `crates/app/src/migration/mod.rs`; storage itself never emits `RelocationCommitted`.
- **Some public helpers have no production caller yet.** `CrashDecision`/`after_crash`, `resume()` on each journal, `reconcile_reservations`, `stale_reservations`, `remaining_upload_parts`, `flag_reason_for_error` and `plan_consolidation` are exercised by tests but not called from `crates/app/src`.

```mermaid
flowchart LR
    A["upload returns at PartsVerified"] --> A1["caller must commit vault then finish"]
    B["rollback swallows failures"] --> B1["RolledBack does not prove objects are gone"]
    C["resume needs stored bytes"] --> C1["MD5 over all, stream from confirmed offset"]
    D["flagged download is Ok"] --> D1["check the flag before using bytes"]
    E["Unknown capacity"] --> E1["account unusable, not unbounded"]
    F["duplicate account ids"] --> F1["reported as PlacementOverflow"]
```

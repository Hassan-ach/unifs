# unifs-storage

Crate specification for placement and splitting, space reservations, the journaled upload, download, delete, migration and consolidation state machines, transfer verification, retry use, progress events, and the ports through which the storage engine reaches providers, persistence, time, randomness, hashing and content transforms. Companion to technical-spec.md sections 3.1, 3.2, 3.3, 4.1, 4.3, 4.4, 4.5, 6, 7.5, 7.6, 9, 10 (all), 12.2 and 14, and blueprint.md sections 3.3, 7, 8, 9, 14 and 16.

---

## 1. Purpose and boundaries

### 1.1 What this crate does

- Decides where a file's stored bytes live: one whole part when a single active account can hold them, otherwise the smallest number of parts, in a deterministic order (technical-spec.md 10.1; blueprint.md 8).
- Computes exact stored size from the crypto container geometry and hands that value to placement (technical-spec.md 7.5; specs/unifs-crypto.md 4.5).
- Plans migrations after an account is removed and optional consolidation of split files, reusing the placement rules (technical-spec.md 12.2; blueprint.md 8.5).
- Owns the pure state machines and crash decisions for upload, download, delete, migration and consolidation, and drives their effects through ports (technical-spec.md 4.1 rule 3, 10.2, 10.3, 10.6, 12.2).
- Persists progress through a journal port: operation kind, state, plan, upload token, confirmed offset, provider object id, provider checksum and application hash (technical-spec.md 10.2, 10.3, 10.5, 10.6).
- Reserves and releases space through a reservation port, and reconciles reservations left by dead transactions on startup (technical-spec.md 10.5).
- Verifies provider size, provider checksum and BLAKE3 over stored bytes at upload, and provider metadata plus BLAKE3 at download, flagging a mismatch without deleting or repairing (technical-spec.md 7.6, 10.2, 10.3; blueprint.md 14).
- Applies the retry decision of `unifs-support` and calls an injected retry control before a retry; it never sleeps or spawns (technical-spec.md 10.4; specs/unifs-support.md 6.2).
- Emits raw progress events through an injected sink; coalescing to the bus rate belongs to `unifs-app` (technical-spec.md 4.5, 5.2).

### 1.2 What this crate must never do

- Perform I/O directly: no network, filesystem, SQLite, credential store, browser, OS clock, OS randomness, sleeping or task spawning (technical-spec.md 4.1, 4.6; AGENTS.md).
- Own SQLite, the journal tables, the reservation tables or the vault format. It declares the journal and reservation ports; `unifs-app` supplies adapters, usually backed by `unifs-db` (technical-spec.md 3.2 rule 4, 9).
- Depend on a concrete provider, name Google Drive, or pick provider folder names. It calls `unifs_provider_api::StorageProvider` only (technical-spec.md 3.2 rule 3, 6.1).
- Extract media metadata or build thumbnails. The caller prepares the MIME type, media metadata and thumbnail before upload (blueprint.md 3.8; technical-spec.md 3.1).
- Encrypt or decrypt with a new algorithm. It calls the crypto container primitives through a transform port and verifies the result (technical-spec.md 7.5, 7.6).
- Write vault operations or change records. It hands a typed commit value to a commit port owned by the composing crate (technical-spec.md 8.3, 9.2).
- Decide rebase winners, revision conflicts or compaction. Those stay in `unifs-sync` and `unifs-vault` (technical-spec.md 11).
- Log secrets, file bytes or provider response text. This crate emits no tracing events (technical-spec.md 4.4).
- Use `unsafe`, or `unwrap`, `expect` or `panic` outside tests (AGENTS.md; workspace lints).

---

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What crosses the boundary |
| --- | --- | --- |
| Depends on | `unifs-types` | `AccountId`, `AccountStatus`, `FileId`, `PartIndex`, `PartStatus`, `NodeStatus`, `EncryptionMode`, `KeyVersion`, `ProviderObjectId`, `CloudObjectName`, `ProviderHash`, `AppHash`, `ProviderTimestamp`, `Timestamp`, `PartRecord`, `StorageConfig` |
| Depends on | `unifs-support` | `Clock`, `Rng`, `RetryPolicy`, `RetryAction`, `retry_decision`, `ErrorKindOf` |
| Depends on | `unifs-provider-api` | `StorageProvider`, `UploadSession`, `DownloadBody`, `ObjectName`, `MimeType`, `ObjectInfo`, `Capabilities`, `LocationKind`, `ProviderObjectId`, `QuotaState`, `ByteRange`, `CancelFlag`, `piece_accepted`, `confirmed_offset_accepted`, `error_kind_of`, `retry_after_ms`, `Error` |
| Depends on | `unifs-crypto` | `ContainerHeader`, `ContainerContentType`, `ContainerEncoder`, `ContainerDecoder`, `container_stored_size`, `encrypt_container`, `decrypt_container`, `read_plaintext_range`, `segments_covering`, `stored_range_for_segments`, `StoredBytesHasher`, `SecretKey`, `Error` |
| Depended on by | `unifs-app` | Upload, download, delete and relocation pipelines; journal, reservation, commit and progress adapters |
| Depended on by | `unifs-sync` | Nothing at first; sync verifies records through types, not through this crate |
| Must not depend on | `unifs-provider-gdrive`, `unifs-provider-mock`, `unifs-db`, `unifs-vault`, `unifs-sync`, `unifs-media`, `unifs-protocol`, `unifs-ui-*` | technical-spec.md 3.2; mock and testkit are dev-dependencies only |

### 2.2 Parent document sections

| Section | Role in this spec |
| --- | --- |
| technical-spec.md 3.1, 3.2 | Crate row; engine crates never know a concrete provider; ports and adapters |
| technical-spec.md 3.3 | Approved external crates |
| technical-spec.md 4.1 | Injected time, randomness, network, filesystem and pure decision logic |
| technical-spec.md 4.3, 4.4 | Stable error kinds; redaction and logging bans |
| technical-spec.md 4.5 | Piece size, concurrency, retry bounds, headroom, progress rate |
| technical-spec.md 6.1, 6.4 | Provider operations, upload session token, confirmed offset, stat, delete |
| technical-spec.md 7.5, 7.6 | Exact stored size, segment geometry, BLAKE3 over stored bytes |
| technical-spec.md 9.1, 9.2 | Journal and reservation tables; writes through the journal first |
| technical-spec.md 10.1 through 10.6 | Placement, upload, download, retry, reservations, delete |
| technical-spec.md 12.2 | Removal and migration state machine |
| technical-spec.md 14, 17 phase 4 | Test layers; placement properties, upload crash points, resume, access-time verification |
| blueprint.md 7, 8, 9, 14 | Parts, random object names, splitting, verification and flagging |

Out of scope here: provider authorization and HTTP (technical-spec.md 6.2, 6.3), vault encoding (8), SQLite schema and apply rules (9), sync conflicts (11), device recovery flows (12.4), message-bus shapes (5).

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| Stored size | Exact cloud byte count of the object: plaintext size for plain files, container size for encrypted files (technical-spec.md 7.5). |
| Placement | Pure choice of one or more accounts and byte lengths for one file's stored bytes (technical-spec.md 10.1). |
| Part plan | One contiguous byte range of the stored object assigned to one account: index, offset, length, account. |
| Free space | Account remaining quota after subtracting reserved bytes and the configured headroom. Unknown capacity contributes zero. |
| Reservation | Space held for an in-flight transaction on one account, keyed by transaction and account (technical-spec.md 10.5). |
| Transaction | One operation id shared by the journal record and its reservations. |
| Journal record | Persisted typed state of one upload, download, delete, migration or consolidation operation. |
| Confirmed offset | Bytes the provider durably accepted for an upload session (technical-spec.md 6.1; specs/unifs-provider-api.md 6.2). |
| Effect | The typed next action a journal transition returns for the driver to perform. |
| Crash decision | A pure answer to "on restart, roll back or roll forward?" for a journal state. |
| Verification | Comparing stored size, provider checksum, provider modification time and BLAKE3 over stored bytes with recorded values (technical-spec.md 7.6, 10.2, 10.3). |
| Flag | The integrity state recorded when verification fails; it never triggers deletion or repair (blueprint.md 14.2). |
| Port | A trait declared here and implemented by `unifs-app` or a test: journal store, reservation store, commit sink, progress sink, flag sink, retry control, hasher factory, crypto transform, provider lookup. |

---

## 4. Public contract

All planning and journal operations are pure. Pipeline operations perform I/O only through their ports and the injected provider. Errors are `storage::Error` from section 7. Asynchronous pipeline operations complete as one future result and name no runtime type. All values are immutable except journals, which advance only through explicit transitions.

### 4.1 Placement and splitting

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| account_free_space | Account space value | Free byte count | — | Section 6.1; unknown capacity yields zero; unlimited yields the largest usable count | storage.placement.overflow |
| plan_placement | Stored size, account space values | Placement plan | — | Section 6.2; ordered parts cover the stored size exactly; deterministic | storage.placement.insufficient_space, storage.placement.overflow |
| plan_migration | Ordered affected parts, remaining account space values | Migration plan | Every part positive | Section 6.3; per-part destination segments cover each source part; deterministic | storage.placement.insufficient_space, storage.placement.overflow |
| plan_consolidation | Stored size, current part count, account space values | Optional placement plan | Current count positive | Section 6.4; returns a plan only when the part count strictly decreases | storage.placement.insufficient_space, storage.placement.overflow |

A zero stored size yields an empty part list (decision log). A file with one part is not a special type; it is a plan with one part.

### 4.2 Provider-independent helpers

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| random_object_name | Rng | Cloud object name and provider object name | — | 16 random bytes; 32 lowercase hex digits; both names equal that text | storage.rng.* from support |
| validate_part_layout | Ordered part plans or part records, stored size | Success | — | Offsets start at zero, are contiguous, lengths positive, the last end equals the stored size; empty is legal only for zero stored size | storage.plan.invalid_layout |
| plan_download_ranges | Part records, stored range | Ordered per-part ranges | Stored range inside the stored size | Section 6.7; only parts that overlap the range appear; each range is clipped | storage.plan.invalid_layout |
| verify_part_metadata | Part record, provider object information | Success | — | Section 6.8; size, provider checksum when both sides carry one, and provider modification time must match | storage.verify.metadata, storage.verify.provider_size, storage.verify.checksum |
| verify_uploaded_part | Expected length, expected MD5, part object information | Success | — | Provider size equals the expected length; a present provider checksum equals the expected MD5 | storage.verify.provider_size, storage.verify.checksum |
| retry_action | Error, attempt, policy | `RetryAction` | Policy from a validated configuration | Equal to the support decision table for the error kind and advertised retry-after | — |

### 4.3 Journal state machines

Every journal exposes start, apply, resume and crash decision. Apply returns an effect or rejects the event for the current state. Resume returns the effect for the persisted state without mutating. The crash decision is defined in section 6.10. Operations are in-memory values; persistence is the journal port.

| Journal | States | Effects | Section |
| --- | --- | --- | --- |
| Upload | Planned, Reserved, Uploading, PartsVerified, VaultCommitInFlight, VaultCommitted, Complete, RolledBack | Reserve, UploadPart, VerifyParts, CommitVault, ResolveVaultCommit, DeleteParts, ReleaseReservations, Finish, None | 6.9 |
| Download | Planned, PartsChecked, Streaming, Verified, Done, Flagged | CheckMetadata, Stream, Verify, Flag, Finish, None | 6.11 |
| Delete | Planned, MarkedDeleting, PartsDeleted, NodeRemoved, Done | CommitDeleting, DeleteParts, CommitRemoval, Finish, None | 6.12 |
| Relocation | Planned, Reserved, Copied, Verified, Committed, OldDeleted, Done, RolledBack | Reserve, CopyParts, VerifyCopies, CommitVault, DeleteOldParts, ReleaseReservations, Finish, None | 6.13 |

### 4.4 Journal port

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| save | Journal record | Success | Record belongs to this crate | The record is durable when the call returns; a later load returns an equal value. The caller persists `VaultCommitInFlight` with the change-record name before uploading the vault commit and reaches `Complete` only after the commit wins | storage.journal.store |
| begin_vault_commit | upload journal, change-record name, journal store, timestamp | success | Journal at `PartsVerified` or `VaultCommitInFlight` | `VaultCommitInFlight` with the record name stored; a repeated call replaces the name before a retried upload | storage.journal.* |
| finish_upload | upload journal, journal store, reservation store, timestamp | success | Journal at `VaultCommitInFlight` | VaultCommitted then Complete; reservations released | storage.journal.* |
| finish_delete | delete journal, journal store, timestamp | success | Journal at `NodeRemoved` | Done | storage.journal.* |
| load | Operation id | Optional record | — | Absent means no record | storage.journal.store |
| remove | Operation id | Success | — | Absent is success | storage.journal.store |
| list | — | Records | — | Every live record; order is not significant | storage.journal.store |

The port is synchronous and safe to share. This crate never serializes a record itself, so upload tokens are not copied into any format owned here. A record containing a token must be persisted and dropped without logging (technical-spec.md 4.4, 7.7).

### 4.5 Reservation port

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| set | Transaction id, account id, byte count | Success | — | Idempotent replacement for that pair; repeating with equal bytes changes nothing | storage.reservation.store |
| release | Transaction id, account id | Success | — | Idempotent; absent is success | storage.reservation.store |
| release_transaction | Transaction id | Success | — | Idempotent; every pair for that transaction is removed | storage.reservation.store |
| list | — | Reservations | — | Every current reservation | storage.reservation.store |

Pure helpers aggregate a placement plan into per-account byte counts, reserve it, release a transaction, compute stale reservations for transactions with no live journal record, and reconcile them. Aggregation uses checked addition.

### 4.6 Provider lookup, commit, progress, flag, retry, hasher and transform ports

| Port | Operations | Behavior |
| --- | --- | --- |
| Provider lookup | provider for account id | Returns the connected provider or a typed missing-provider error. The caller supplies the map. |
| Commit sink | commit a typed storage change | Writes one change record through the composing crate. Values: upload committed, delete marked, delete removed, relocation committed, relocation old parts deleted. |
| Progress sink | emit event | Receives operation id, phase, completed bytes and total bytes. Never blocks on the bus. |
| Flag sink | flag file | Receives file id and a stable reason token. Never deletes. |
| Retry control | before retry with delay | Performs the wait the retry decision chose. A test records calls; a runtime adapter sleeps. This crate never sleeps itself. |
| Hasher factory | new incremental hasher | Returns a hasher whose final value is BLAKE3 over exactly the fed bytes. Production uses `unifs-crypto`; tests may use a deterministic stub. |
| Crypto transform | stored size, buffered encode and decode, range decode, stored range, incremental encoder and decoder | Section 5.4. Production uses the `unifs-crypto` container; tests may use an identity transform. |

Ports are injected per pipeline call. This crate stores no port implementation and no global state.

### 4.7 Upload pipeline

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| upload | Request, ports | Upload outcome: file id, ordered committed parts, whole stored size, whole application hash | Profile and plaintext consistent; accounts carry fresh free space | Section 6.5. Buffers the plaintext and delegates to the streaming upload | any pipeline error from section 7 |
| upload_stream | Request, plaintext source, ports | Upload outcome: file id, ordered committed parts, whole stored size, whole application hash | Profile consistent with the plaintext the source yields; accounts carry fresh free space | Section 6.5. Reads only bounded chunks, encrypts and hashes incrementally, and keeps at most one part piece and one container segment buffered | any pipeline error from section 7 |
| resume_part | Provider, upload token, persisted confirmed offset, part plan, stored bytes, ports | Finished part information | Token still valid; persisted offset accepted for the part | Section 6.6. Sends only from the provider's confirmed offset and never rewinds | any pipeline error from section 7 |

The upload pipeline begins a new operation. A caller that finds an existing record on startup uses the journalled crash decision before starting again: rollback deletes the recorded objects and releases reservations; a committed record is rolled forward by releasing reservations; a record at `VaultCommitInFlight` is resolved by listing the log for its stored record name, rolling forward when that object is the revision winner and rolling back when it is absent or lost.

### 4.8 Download pipeline

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| download | Request, ports | Plaintext bytes, ordered part records, optional flag reason, flagged boolean | Part records are complete and inside one file | Section 6.7. Collects the plaintext through the streaming download | any pipeline error from section 7 |
| download_to | Request, plaintext sink, ports | Summary: file id, plaintext length, ordered part records, optional flag reason | Part records are complete and inside one file | Section 6.7. Every part is stat-checked before any body opens; authenticated plaintext is written to the sink as it is decoded; a mismatch flags and returns without deleting | any pipeline error from section 7 |

### 4.9 Delete pipeline

| Operation | Input | Output | Preconditions | Postconditions | Errors |
| --- | --- | --- | --- | --- | --- |
| delete_objects | Request, ports | Delete outcome | One file and its part locations | Section 6.12. Marking deleting is committed before any provider delete; a missing object counts as deleted; removal is committed last | any pipeline error from section 7 |
| resume_delete | Operation id, ports | Delete outcome | A persisted delete record | Continues forward from the persisted state; idempotent provider deletes | any pipeline error from section 7 |

---

## 5. Data and formats

This crate owns no on-disk or wire format. It carries values defined by `unifs-types` and `unifs-provider-api`. Journal and reservation shapes below are logical; the port adapter chooses the storage encoding.

### 5.1 Account space

| Field | Type | Rule |
| --- | --- | --- |
| account id | AccountId | Unique in the input |
| status | AccountStatus | Only `active` participates |
| priority | 32-bit unsigned | Lower value is earlier in the deterministic order |
| capacity | Known bytes, Unlimited, or Unknown | From the provider quota state |
| reserved bytes | 64-bit unsigned | Sum of live reservations for that account |
| headroom bytes | 64-bit unsigned | `placement.headroom` from configuration |

Free space is capacity minus reserved minus headroom, saturating at zero. Known capacity smaller than the deductions yields zero. Unlimited capacity yields the largest representable byte count after deductions. Unknown capacity yields zero.

### 5.2 Placement plan

| Field | Type | Rule |
| --- | --- | --- |
| stored size | 64-bit unsigned | The exact value used for planning |
| parts | ordered list | Part index starts at zero and increases by one; offsets are contiguous from zero; lengths positive; account ids from the input |

A plan with zero parts is legal only when the stored size is zero.

### 5.3 Migration plan

| Field | Type | Rule |
| --- | --- | --- |
| segments | ordered list | Each segment names the source file, source part index, source byte offset, target account, file byte offset and byte length |
| segments per source part | one or more | They cover the source part exactly and preserve its file offset range |

Segments are ordered by source part order, then by increasing source offset.

### 5.4 Object profile and transform

| Field | Type | Rule |
| --- | --- | --- |
| file id | FileId | Binding id for the container and the plaintext target |
| key version | KeyVersion | Non-zero |
| encryption mode | EncryptionMode | `encrypted` or `plain` |
| segment size | 32-bit unsigned | Container segment size from the vault `StorageConfig` |
| plaintext size | 64-bit unsigned | Original file byte count |

For plain mode the stored size equals the plaintext size. For encrypted mode the stored size is the container stored size for that plaintext size and segment size. The production transform creates a file-content container whose binding id is the file id and whose binding number is zero, and authenticates that binding on decode. A range decode authenticates only the segments covering the requested range; it deliberately cannot detect damage in segments it did not read. The incremental encoder consumes plaintext chunks and produces the same stored stream as the buffered encode; the incremental decoder consumes stored chunks, authenticates each complete segment, and returns plaintext chunks, buffering at most one segment and one incomplete header. Both incremental operations reject a total size different from the profile.

### 5.5 Upload part journal

| Field | Type | Rule |
| --- | --- | --- |
| part plan | Part plan | Immutable for the operation |
| cloud object name | Optional cloud object name | Set before begin upload |
| upload token | Optional upload token | Set from begin or resume; wiped on drop |
| confirmed offset | 64-bit unsigned | Never exceeds the part length; persisted after every successful piece |
| provider object id | Optional provider object id | Set after finish |
| provider hash | Optional provider hash | Set after finish |
| application hash | Optional application hash | BLAKE3 of the part's stored bytes |
| provider modification time | Optional provider timestamp | From finish |
| status | Part status | `pending`, `verified`, or `deleting` |

### 5.6 Journal records

| Field | Type | Rule |
| --- | --- | --- |
| operation id | Operation id | Random 16 bytes; stable for the transaction |
| file id | FileId | The file being transferred or removed |
| state | Journal state | One of the states in section 4.3 |
| created at, updated at | Timestamp | From the injected clock; updated at never moves backward in one record |
| payload | Type-specific | Upload plan and part progress; download counters and flag; delete part locations; relocation plan and commit flag |

### 5.7 Progress and flag values

| Value | Members |
| --- | --- |
| Phase | Planned, Reserved, Uploading, Verifying, Downloading, Committing, Deleting, Relocating, Done, Flagged |
| Flag reason | MetadataMismatch, ProviderSizeMismatch, ChecksumMismatch, AppHashMismatch, DownloadShort, DecodeFailed |

No progress event carries file bytes, object names or tokens. Byte counts and phase are enough for the UI.

---

## 6. Behavior

### 6.1 Free space and deterministic order

1. Keep only active accounts.
2. Compute free space per section 5.1 with checked saturating arithmetic.
3. The deterministic order is ascending priority, then ascending account id byte order. It is the tie-break for every choice.
4. Duplicate account ids in the input are a caller error and return a placement overflow error; they are never merged silently.

### 6.2 Placement

1. A stored size of zero yields an empty plan without consulting accounts.
2. Candidates are active accounts with free space at least the stored size. When any exist, choose the candidate with the smallest free space. Ties use the deterministic order. The whole file is one part.
3. Otherwise split. Order accounts by descending free space, ties by the deterministic order. Fill each account with the smaller of its free space and the remaining bytes. Skip accounts with zero free space. Offsets follow the filled order. Continue until the remaining bytes are zero.
4. If the summed free space is smaller than the stored size, return insufficient space with the required and available counts.
5. The result always satisfies: parts sum to the stored size; no part exceeds its account's free space; a split occurs only when no single account fits; equal inputs produce equal plans.
6. Overflow in offsets or accounted bytes is an error, never a wrapped value.

### 6.3 Migration planning

1. Availability starts from the supplied remaining accounts.
2. Process affected parts in the supplied order. For each part, choose the smallest free block that fits the whole part, using the deterministic order for ties. When none fits, split the part by descending free space exactly as placement splits a file.
3. Allocate the chosen space immediately so the next part sees the reduced availability.
4. Segments preserve the source file offset range; a split part yields adjacent segments in increasing offset order.
5. Insufficient total space returns insufficient space and no partial plan.
6. The plan does not delete, reserve, copy or commit anything; it is pure.

### 6.4 Consolidation planning

1. Run placement for the file's stored size against the supplied free space, treating the current parts as still occupying their accounts until committed.
2. Return the plan only when its part count is strictly smaller than the current part count.
3. Return no plan when the account set offers no improvement.
4. Insufficient space is reported as an error, not as "no plan", so the caller can distinguish "cannot improve" from "cannot move".
5. Consolidation follows the relocation journal and the same commit rule as migration.

### 6.5 Upload

1. Compute the exact stored size through the transform. Feed the plaintext to the transform's incremental encoder as parts are sent; the encoder seals segments as bytes arrive. A plaintext length different from the profile or a final stored length different from the computed size is an integrity error, and any part already uploaded is rolled back.
2. Compute BLAKE3 over the whole stored object and over each planned part's stored slice with a fresh hasher.
3. Re-read quota before planning is the caller's responsibility: the request carries fresh account space values. Plan placement.
4. Create the upload journal in Planned, persist it, transition to Reserved with effect Reserve, reserve each account's aggregate bytes, and persist again. Reservation precedes every provider call.
5. For each part in plan order: choose a provider for the account, ensure the data location, generate a fresh random object name, begin an upload of exactly the part length, persist the token with confirmed offset zero, and persist after every successful piece.
6. Piece length is the configured transport piece size rounded down to the provider alignment; the final piece may be shorter and ends at the part end. Zero length parts do not exist.
7. Before each send, send at the confirmed offset. On a transient or rate-limited failure, ask the retry policy. A retry asks the retry control to wait, then reads the provider's confirmed offset and resumes from it, never rewinding. The confirmed offset is persisted after each success.
8. Finish the part, then verify size and provider checksum with section 6.9 and compute the part application hash. Persist provider object id, provider hash, modification time and application hash.
9. When every part is verified, persist PartsVerified. Persist VaultCommitInFlight with the structural change-record name before uploading that record, then commit one upload change through the commit sink. Only after the record is known to be the revision winner persist VaultCommitted.
10. Release every reservation, persist Complete, and emit a final progress event.
11. Any failure before the commit is rolled back: delete every object recorded for the operation, ignoring delete-not-found, release reservations, persist RolledBack. A failure or crash at VaultCommitInFlight is resolved by listing the log for the stored record name: when that object is the revision winner, apply it when needed, release reservations, and persist VaultCommitted then Complete; when it is absent or lost, delete the recorded objects, release reservations, and persist RolledBack. Any failure after a winning commit is rolled forward: release reservations, persist as far as possible, and return the error. No state after a winning commit deletes a committed part.

### 6.6 Resume from confirmed offset

1. Resume the session with the persisted token.
2. Read the provider's confirmed offset. It must be no smaller than the persisted offset and no larger than the part length; otherwise return an integrity error.
3. Persist the provider offset, then send pieces from it.
4. A missing session is a not-found error for the part, so the caller restarts that part; the retry policy never replays a not-found error.
5. A resumed part uses the same object name and length; the final finish verifies the same way as a fresh upload.

### 6.7 Download

1. Validate the part layout against the stored size before any provider call.
2. For every part in order: stat the object, then compare provider size, provider checksum when both sides carry one, and provider modification time with the record. A mismatch transitions the journal to Flagged, emits the flag and returns without opening any body, without deleting and without repairing.
3. Open each part in order, read chunks until the planned length is delivered, feed every stored byte to a per-part hasher, and push it to the transform's incremental decoder. A body that ends early is a download-short integrity error and a flag.
4. Compare each part's BLAKE3 with the record. A mismatch is an application-hash integrity error and a flag.
5. A full read writes authenticated plaintext to the sink as each chunk is decoded, then flushes the final segment, and rejects a decoded length different from the profile. A partial read fetches the container header and only the stored ranges covering the requested plaintext range, then decodes and authenticates only those covering segments; it never buffers the whole object. A decode failure is an integrity error and a flag.
6. Emit progress after each chunk and at completion. A flagged result is a successful outcome carrying the flag, not a crash: the UI shows the file as flagged and the operation is complete.
7. Nothing in this pipeline deletes, repairs or overwrites an object.

### 6.8 Verification rules

1. Upload size: the provider's finished object size equals the planned part length.
2. Upload checksum: when the provider reports a checksum, it equals the MD5 of that part's stored bytes. A provider with no checksum is accepted because the application hash still covers the bytes.
3. Upload application hash: BLAKE3 of the part's stored bytes. The whole-file hash is BLAKE3 over the concatenation in part order.
4. Access metadata: provider size equals the recorded part length; provider checksum, when both record and provider carry one, is equal; provider modification time equals the recorded value. Missing provider checksum with a recorded checksum is a mismatch for access-time comparison, because the recorded value is the comparison anchor.
5. Download bytes: the delivered stored length equals the expected length; each part hash matches its record; container authentication passes for every decoded segment.
6. All comparisons are constant-time only where the underlying crypto type provides it. No comparison result includes file bytes in an error.

### 6.9 Journal transitions

Upload states in order: Planned, Reserved, Uploading, PartsVerified, VaultCommitInFlight, VaultCommitted, Complete. RolledBack is terminal and reachable before a winning VaultCommitted. Every transition is exactly one step; repeated and skipped events are rejected.

| Current | Event | Next | Effect |
| --- | --- | --- | --- |
| Planned | Reserve | Reserved | Reserve |
| Reserved | BeginPart | Uploading | UploadPart |
| Uploading | PieceSent | Uploading | UploadPart |
| Uploading | PartFinished | Uploading | UploadPart or VerifyParts when it was the last part |
| Uploading | PartsVerified | PartsVerified | CommitVault |
| PartsVerified | VaultCommitStarted | VaultCommitInFlight | CommitVault |
| VaultCommitInFlight | VaultCommitted | VaultCommitted | ReleaseReservations |
| VaultCommitted | Finish | Complete | Finish |
| Planned, Reserved, Uploading, PartsVerified, VaultCommitInFlight | Rollback | RolledBack | DeleteParts then ReleaseReservations |

A zero-part upload moves from Reserved directly to PartsVerified.

### 6.10 Crash decisions

| Journal and state | Decision |
| --- | --- |
| Upload Planned, Reserved, Uploading, PartsVerified | Roll back: delete recorded objects, release reservations |
| Upload VaultCommitInFlight | Resolve by listing the log for the stored record name: a winning record rolls forward, an absent or losing record rolls back |
| Upload VaultCommitted | Roll forward: release reservations, complete |
| Upload Complete, RolledBack | Nothing |
| Download Planned, PartsChecked, Streaming | Resume from the persisted state; restart the current read |
| Download Verified, Done, Flagged | Nothing |
| Delete Planned | Abort: nothing remote changed |
| Delete MarkedDeleting, PartsDeleted, NodeRemoved | Roll forward; parts already missing count as deleted |
| Relocation Planned, Reserved, Copied, Verified | Roll back: delete only the new copies, release reservations, leave old parts |
| Relocation Committed, OldDeleted | Roll forward: delete old parts if not already done, then complete |
| Relocation Done, RolledBack | Nothing |

### 6.11 Download journal

States: Planned, PartsChecked, Streaming, Verified, Done, Flagged.

| Current | Event | Next | Effect |
| --- | --- | --- | --- |
| Planned | PartsChecked | PartsChecked | Stream |
| PartsChecked | StreamStarted | Streaming | Verify |
| Streaming | Verified | Verified | Finish |
| Verified | Finish | Done | None |
| Planned, PartsChecked, Streaming | Mismatch | Flagged | Flag |

A flagged read is terminal. Resume re-runs from the persisted state because a download changes nothing remote.

### 6.12 Delete journal

States: Planned, MarkedDeleting, PartsDeleted, NodeRemoved, Done.

| Current | Event | Next | Effect |
| --- | --- | --- | --- |
| Planned | Marked | MarkedDeleting | DeleteParts |
| MarkedDeleting | PartsDeleted | PartsDeleted | CommitRemoval |
| PartsDeleted | NodeRemoved | NodeRemoved | Finish |
| NodeRemoved | Finish | Done | None |
| Planned | Abort | Planned | None |

The delete pipeline commits the deleting status before its first provider delete. A provider delete-not-found is success. If an account is unreachable, the record stays at MarkedDeleting or PartsDeleted and the operation resumes later; the file stays hidden as deleting. After MarkedDeleting the operation has no rollback.

### 6.13 Relocation journal

States: Planned, Reserved, Copied, Verified, Committed, OldDeleted, Done, RolledBack. It serves migration and consolidation; the kind is recorded but the transition table is shared.

| Current | Event | Next | Effect |
| --- | --- | --- | --- |
| Planned | Reserve | Reserved | CopyParts |
| Reserved | Copied | Copied | VerifyCopies |
| Copied | Verified | Verified | CommitVault |
| Verified | Committed | Committed | DeleteOldParts |
| Committed | OldPartsDeleted | OldDeleted | ReleaseReservations |
| OldDeleted | Finish | Done | Finish |
| Planned, Reserved, Copied, Verified | Rollback | RolledBack | DeleteNewParts then ReleaseReservations |

Before Committed, rollback deletes only the new copies. After Committed, every step rolls forward. Old objects are deleted only after the new revision is committed and synced.

### 6.14 Retry

1. The decision is `unifs-support`'s table over kinds and attempts. This crate adds no second rule.
2. Attempts start at zero and increase by one after every failed call for the same logical step.
3. Transient and rate-limited errors retry with jittered backoff below the configured maximum. Quota-exceeded waits only when the provider advertised a retry-after. Auth-expired and user-action-required surface to the user. Not-found, integrity, conflict and bug fail immediately.
4. Before a retry the pipeline calls the retry control with the chosen delay. It never sleeps, polls or spawns.
5. A failed piece send re-reads the confirmed offset before resending. A failed upload begin or download open is retried only while the attempt budget allows.
6. A missing upload session is not retried by policy; the caller begins a new part.

### 6.15 Reservations and startup reconciliation

1. Reserve the aggregate per-account bytes of a plan in one journal step before any provider call.
2. Release on commit, rollback or a terminal journal state.
3. On startup, read every reservation and every live journal record. A reservation whose transaction has no live record is stale.
4. Release stale reservations through the idempotent release operation. Repeating reconciliation changes nothing.
5. Reservations never go negative; releasing an absent pair is success. Checked arithmetic rejects overflow when aggregating.

### 6.16 Progress and events

1. Emit Planned after the journal is created.
2. Emit Reserved after reservations exist.
3. Emit Uploading or Downloading with completed bytes after each piece or chunk, and once at the start.
4. Emit Verifying before verification, Committing before the commit call, Deleting before provider deletes, Relocating for migration copies, Done at completion, Flagged when a mismatch is found.
5. Completed bytes never exceed total bytes. A zero-total operation emits zero completed at Done.
6. Byte counts are stored-object bytes, not plaintext bytes, so progress matches remote transfer.

### 6.17 Concurrency, ordering and idempotence

- Plans, journals and events are immutable values; only journals change, through transitions.
- The journal store and reservation store are safe to share. One transaction is driven by one caller at a time.
- Provider calls for different accounts may overlap in a future concurrent adapter; this pipeline version processes parts in order. The concurrency configuration is read by the caller and does not alter plan determinism.
- Every transition, reservation release, provider delete and reconciliation step is idempotent when repeated after a crash.
- Ordering is deterministic for equal inputs, so a resumed operation rebuilds the same plan from the same account space.

### 6.18 Crash points

Crash injection is tested at every journal state and at the boundary after each side effect: after reservation, after each provider begin, after each piece, after finish, after verify, after commit, after release, after each delete, and after each relocation copy. The assertion is always one of: resumes forward without data loss, rolls back deleting only new objects and releasing reservations, or reports the operation as already complete/rolled back. No crash point may leave a reservation that is not owned by a live record, or delete an old part before the commit is durable.

---

## 7. Errors

### 7.1 Error type

One `thiserror` enum, `storage::Error`. Each variant carries a stable code, a safe numeric context where useful, and never file bytes, object names, tokens, credentials or provider response text. `code()` returns the stable code; `stable_kind()` returns one of the nine kinds of technical-spec.md 4.3; `ErrorKindOf` is implemented. Provider, crypto and support failures are wrapped and keep their own stable code and kind so retry and user prompts see the original outcome.

### 7.2 Catalog

| Code | Kind | Situation |
| --- | --- | --- |
| storage.placement.insufficient_space | QuotaExceeded | Total free space is below the required stored bytes |
| storage.placement.overflow | Bug | Offset, length or free-space arithmetic overflowed |
| storage.plan.invalid_layout | Integrity | Part layout is empty for nonzero size, discontinuous, overlapping or past the stored size |
| storage.journal.invalid_transition | Bug | Event not valid for the current state |
| storage.journal.missing | NotFound | A persisted record required for resume does not exist |
| storage.journal.store | Bug | The journal port failed |
| storage.reservation.store | Bug | The reservation port failed |
| storage.reservation.overflow | Bug | Aggregated reservation bytes overflow |
| storage.provider.missing | Bug | No provider is mapped for an active account |
| storage.commit.failed | Bug | The commit port failed |
| storage.crypto.key_missing | Bug | Encrypted profile supplied without a key |
| storage.crypto.stored_size | Bug | Transform produced a length different from its computed stored size |
| storage.verify.provider_size | Integrity | Provider size differs from the expected part length |
| storage.verify.checksum | Integrity | Provider checksum differs from the expected MD5 |
| storage.verify.app_hash | Integrity | BLAKE3 over stored bytes differs from the record |
| storage.verify.metadata | Integrity | Provider metadata differs from the recorded part |
| storage.verify.download_short | Integrity | A download body delivered fewer bytes than its plan |
| storage.transfer.piece_rule | Bug | A piece violates the provider alignment rule |
| storage.transfer.offset | Bug | A send offset is not the confirmed offset |
| storage.transfer.incomplete | Bug | Finish was attempted before the confirmed offset reached the size |
| storage.transfer.source | Transient | The caller-supplied plaintext source failed; the caller maps it to its own error |
| storage.transfer.sink | Transient | The caller-supplied plaintext sink failed; the caller maps it to its own error |

Wrapped codes: every `unifs_provider_api::Error` keeps its provider code and kind, every `unifs_crypto::Error` keeps its crypto code and kind, and `unifs_support::Error` keeps its support code and kind. A provider cancel is `UserActionRequired`; a provider session-missing is `NotFound`; a crypto authentication failure is `Integrity`; an injected RNG or clock failure is `Bug`.

Insufficient space uses `QuotaExceeded` because the remedy is more capacity; the app turns it into an actionable message. Placement is a pure decision, so it does not retry.

### 7.3 Bus boundary

This crate does not assemble the three-field bus envelope. `unifs-protocol` maps the code and kind and builds context without secrets (technical-spec.md 4.3).

---

## 8. Configuration

| Concern | Owner | Detail |
| --- | --- | --- |
| Transport piece size | `unifs-support` `AppConfig` | Default 8 MiB; rounded down to provider alignment per part |
| Piece alignment, checksum algorithm, range reads | `unifs-provider-api` capabilities | Read per account at transfer time |
| Concurrency per account | `unifs-support` `AppConfig` | Read by the caller; this pipeline version orders parts sequentially |
| Retry maximum, backoff base and cap | `unifs-support` `AppConfig` | Used through `RetryPolicy` and the support decision table |
| Placement headroom | `unifs-support` `AppConfig` | Supplied in each account space value |
| Container segment size, encryption default | `unifs-types` `StorageConfig` | Supplied in the object profile |
| Progress coalescing | `unifs-app` | This crate emits raw events; the app applies `bus.progress_max_rate` |
| Journal and reservation storage | `unifs-app` adapter, usually `unifs-db` | This crate declares the port only |

No tunable is hard-coded in decision logic. The only literals are the random part-name length (16 bytes) and fixed provider limits already owned by provider-api and crypto.

---

## 9. Security and privacy

| Rule | Detail |
| --- | --- |
| Secrets | Upload tokens live only in journal records and are wiped by the provider-api type on drop; keys are borrowed for one transform call and never copied into journals or errors |
| File bytes | Stored and plaintext bytes are fed to the hasher and provider, never to an event or an error |
| Object names | Random 128-bit names; a name reveals no file name, folder or extension |
| Logging | No tracing dependency and no log events in this crate |
| Errors | Numeric context only: lengths, offsets, counts, attempts. No provider text, URL, token, key or display identifier |
| Deletion | Only a delete operation deletes; a verification failure never deletes or repairs |
| Flags | A flag is a recorded observation; this crate does not overwrite the remote object or local metadata beyond the typed commit value |
| Trust boundary | Provider metadata and bytes are untrusted and are always compared or authenticated before acceptance |

---

## 10. External crates

| Crate | Role | Source |
| --- | --- | --- |
| thiserror | `storage::Error` | technical-spec.md 3.3 |
| md-5 | Upload-time MD5 of each part's stored bytes | technical-spec.md 3.3 |
| proptest | Dev-dependency for placement, migration and reservation properties | technical-spec.md 3.3 |
| unifs-provider-mock | Dev-dependency for upload, download, delete and resume integration tests | technical-spec.md 3.1, 6.4 |
| unifs-testkit | Dev-dependency for the manual clock used by integration tests | technical-spec.md 3.1, 6.4 |
| unifs-types, unifs-support, unifs-provider-api, unifs-crypto | Workspace contracts of section 2.1 | technical-spec.md 3.1 |

No `tokio`, `reqwest`, `rusqlite`, `tracing`, `zeroize`, `rand`, `getrandom`, `uuid` or `serde` dependency is added. Random bytes, time, storage and waiting are injected. Any further dependency requires the AGENTS.md approval path.

---

## 11. Test plan

Ordered micro-features for TDD. Each starts with a failing test verified for the intended reason, ends green, and then runs fmt, clippy, nextest, the dependency-rule script and deny. Layers follow technical-spec.md 14.

| # | Name | Spec section | Layer | Key cases including edges and failures |
| --- | --- | --- | --- | --- |
| 1 | error_catalog | 7 | unit | Every code's literal value and kind; wrapped provider, crypto and support errors keep their code and kind; Display contains no sample secret |
| 2 | placement_fit | 4.1, 6.1, 6.2 | unit | One account fits; best fit chooses the smallest free block; tie uses priority then id; inactive and unknown-capacity accounts excluded; headroom and reservations reduce free space; zero stored size yields no parts |
| 3 | placement_split | 6.2 | unit | No single fit; split fills most-free first; minimal part count; exact boundary where free equals size; insufficient total; overflow; offsets contiguous; parts sum to size |
| 4 | placement_properties | 6.2 | property | Random account sets and sizes: sum equals stored size; no part exceeds its free space; a split occurs only when no single account fits; deterministic across input permutations; equal input equals equal output |
| 5 | migration_and_consolidation | 6.3, 6.4 | unit, property | Whole-part move; split part preserves offsets; deterministic smallest-fit; insufficient space returns no partial plan; consolidation returns a plan only when part count decreases; consolidation insufficient space is an error |
| 6 | journal_upload | 6.9, 6.10 | unit | Happy path through every state; skipped and repeated events rejected; zero-part path; resume effect per state; crash decision at every state: rollback before commit, forward after, nothing terminal |
| 7 | journal_download_delete_relocation | 6.10, 6.11, 6.12, 6.13 | unit | Download flag path and resume points; delete no rollback after marking and forward resume; relocation rollback deletes only new parts and forward after commit; crash decision at every state |
| 8 | reservations | 4.5, 6.15 | unit, property | Aggregate plan; idempotent set and release; release transaction removes every pair; stale computation with no live record; reconciliation releases only stale; overflow rejected |
| 9 | names_layout_ranges | 4.2, 6.7 | unit, property | Random name is 32 lowercase hex and stable from a seeded RNG; layout accepts contiguous parts and rejects gaps, overlaps, zero length and past-end; download range clips each overlapping part and omits others |
| 10 | verification | 4.2, 6.8 | unit, known-answer | MD5 of empty and `abc` fixtures; size mismatch; checksum mismatch; missing provider checksum at upload accepted; recorded checksum with missing provider checksum at access flagged; metadata time and size mismatches; BLAKE3 mismatch |
| 11 | retry_use | 4.2, 6.14 | unit | Transient and rate-limited retry below the maximum and fail at it; quota with and without retry-after; auth, user action, not-found, integrity, conflict and bug fail; retry control receives the chosen delay and is not called on fail |
| 12 | upload_mock | 4.7, 6.5 | integration, contract | One-part and two-account split upload against the mock; objects stat with expected size and MD5; committed change has ordered parts; reservations released after commit; journal ends Complete |
| 13 | upload_resume_and_checksum | 4.7, 6.6, 6.8 | integration, crash | Fail after N bytes, read confirmed offset, resume through `resume_part`, finish and verify bytes; persisted token and offset in the journal; size and checksum mismatch leave the operation rolled back before commit |
| 14 | download_mock | 4.8, 6.7 | integration | Full round trip; metadata mismatch after external modify flags and does not delete; app-hash mismatch flags; range read returns the requested plaintext slice and authenticates covering segments; part order preserved |
| 15 | delete_mock | 4.9, 6.12 | integration | Mark before delete; missing object counts as deleted; second run is idempotent; resume from MarkedDeleting and PartsDeleted; no commit after failure stays resumable |
| 16 | provider_mock_integration | 4.7, 4.8, 4.9 | integration | The mock factory's two accounts, small alignment and range-enabled configuration drive a full upload, access verification, download and delete; failure injection is used only for the intended case |

Coverage: at least 85% line coverage for the crate overall, with the placement, migration, consolidation, journal transition and crash-decision paths exercised by unit and property suites (technical-spec.md 14).

---

## 12. Fixtures

| Asset | Location | Purpose |
| --- | --- | --- |
| placement_cases.txt | crates/unifs-storage/tests/fixtures/ | Account rows, stored size and expected parts for fit, best-fit, split, insufficient and zero cases |
| retry_cases.txt | crates/unifs-storage/tests/fixtures/ | Kind, attempt, retry-after and expected action rows |
| md5_vectors.txt | crates/unifs-storage/tests/fixtures/ | Empty and `abc` MD5 digests for upload verification |
| journal_states.txt | crates/unifs-storage/tests/fixtures/ | One row per operation state with its resume effect and crash decision |

No binary golden file exists for this crate; container and envelope goldens stay in `unifs-crypto` (technical-spec.md 14). Fixtures are text and contain no secrets.

---

## 13. Done criteria

- Every operation in section 4 is implemented and reachable from the library root or a documented public module.
- All 16 micro-features in section 11 were written red first and now pass; no test was weakened, skipped or deleted.
- `cargo fmt --all`, `cargo clippy -p unifs-storage --all-targets -- -D warnings`, `cargo nextest run -p unifs-storage --all-targets`, `bash scripts/check-dependency-rules.sh` and `cargo deny check` pass.
- No comments, rustdoc or spec citations exist in code, fixtures or scripts; no `unsafe`; no `unwrap`, `expect` or `panic` outside tests.
- The crate performs no direct network, filesystem, SQLite, clock, randomness, sleeping or task spawning. All such work crosses a port.
- Journal crash points are covered for every operation kind, and every transition is idempotent under repeat.
- Provider verification and flagging are covered by tests, including mismatch paths that do not delete.
- Dependency manifest matches section 10.
- The spec stays consistent with blueprint.md, technical-spec.md, specs/unifs-types.md, specs/unifs-support.md, specs/unifs-provider-api.md and specs/unifs-crypto.md.

---

## 14. Decision log

| Topic | Decision | Source |
| --- | --- | --- |
| Crate responsibility | Placement, splitting, reservations, transfer and relocation orchestration, journal state machines | technical-spec.md 3.1, 10 |
| Workspace edges | types, support, provider-api and crypto; no concrete provider or database | technical-spec.md 3.1, 3.2 |
| Ports | Journal, reservation, commit, progress, flag, retry, hasher, transform and provider lookup are declared here | technical-spec.md 3.2 rule 4 |
| Zero stored size | A zero-byte plain file has no parts and no cloud object; encrypted empty files still have a container and one part. This avoids a zero-length part record, which `unifs-types` forbids | specs/unifs-types.md 5.8; refined here |
| Unknown quota | Contributes zero free space; the account is not used until a known quota is read | technical-spec.md 6.1; refined here |
| Unlimited quota | Treated as a fit-all candidate with the largest usable count; because finite best-fit is preferred, unlimited space is a fallback rather than the first choice | technical-spec.md 10.1; refined here |
| Insufficient space kind | QuotaExceeded, because the remedy is capacity; the app turns it into a user action | technical-spec.md 4.3, 10.1; refined here |
| Placement order | Ascending priority, then ascending account id bytes; split uses descending free space with the same tie-break | technical-spec.md 10.1; refined here |
| Split rule | Fill largest free block first; final part is the remainder; no zero-length parts | technical-spec.md 10.1 |
| Headroom and reservations | Both subtract from remaining quota before planning; reservations are per account, not per part | technical-spec.md 4.5, 10.5 |
| Migration | Reuses placement per part, may split a part, preserves file offsets, returns no partial plan on failure | technical-spec.md 12.2 |
| Consolidation | Placement result is offered only when the part count strictly decreases; insufficient space is an error | blueprint.md 8.5; technical-spec.md 12.2 |
| Transformation | The transform port offers buffered and incremental forms. The pipeline uses the incremental encoder and decoder, so plaintext and stored bytes move in bounded chunks; the buffered forms remain for small objects, range reads and tests | technical-spec.md 7.5; refined here |
| Upload verification | Provider size and checksum are checked against values computed while streaming; BLAKE3 is recorded per part and per file | technical-spec.md 7.6, 10.2 |
| Download verification | Stat every part before any body opens; metadata mismatch flags immediately; BLAKE3 and container authentication run during the read; partial reads authenticate covering segments only | technical-spec.md 10.3; specs/unifs-crypto.md 5.6 |
| Flagging | A flag is terminal for the operation, returns a successful flagged outcome, and never deletes or repairs | blueprint.md 14.2; technical-spec.md 10.3 |
| Delete | Mark deleting is committed first; provider delete-not-found is success; after marking the operation rolls forward only | technical-spec.md 10.6 |
| Relocation rollback | Before commit, delete only new copies and release reservations; after commit, roll forward and delete old parts only after the commit | technical-spec.md 12.2 |
| Retry | Use the support decision table; this crate calls a retry control for the wait and never sleeps | technical-spec.md 10.4; specs/unifs-support.md 6.2 |
| Piece resend | After a failed send, read the confirmed offset and continue from it; a provider session-missing restarts the part | specs/unifs-provider-api.md 6.6 |
| Journal shape | Typed logical records owned here; no serialization or SQLite schema in this crate | technical-spec.md 3.2 rule 4, 9.1 |
| Journal contents | Upload token and confirmed offset are persisted; keys and plaintext never are | technical-spec.md 10.2, 7.7 |
| Progress | Raw events from this crate; coalescing and bus delivery in the app | technical-spec.md 4.5, 5.2 |
| Concurrency | Parts are transferred sequentially in this version; the plan remains deterministic for a future concurrent adapter | technical-spec.md 4.5; refined here |
| Tests | 16 ordered micro-features, including property suites, crash points and mock integration | technical-spec.md 14, 17 phase 4 |
| Coverage floor | Full line coverage on pure planning and journals; at least 85% overall | technical-spec.md 14 |

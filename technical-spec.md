# Unifs: Technical Specification (v1.0, final)

Nov 25, 2026 · @bagi

Companion to the *Project Specification & Architecture Blueprint v2.1*. The blueprint says **what** Unifs does; this document says **how** it is built: language, crates, formats, protocols and tests. Where this document deviates from or clarifies the blueprint, the change is listed in section 15 and applied in blueprint v2.2.

**Status.** Final. Every decision needed to start development is recorded either in section 2 (decisions you made) or in section 16 (design choices fixed while writing this specification). There are no open questions. Values marked *initial* in 4.5 are starting defaults; the benchmark that confirms them is scheduled work in the build order (section 17), not an open question.

---

## 1. Scope and goals

- Implement the first release described in blueprint section 18: Google Drive only, Linux first, macOS and Windows later.
- Every module is a separate Rust crate. The UI is a replaceable crate that only talks to the core through a message bus.
- Development follows TDD. Every design rule in this document is chosen so that it can be tested without network, disk or real time.

## 2. Decision log

| Area | Decision |
|---|---|
| Language | Rust for everything (core and UI) |
| UI | GPUI, fully isolated from the logic so the UI crate can be replaced |
| Modularity | One crate per module |
| Local storage | SQLite |
| Authentication | OAuth 2.0 with PKCE; each provider implementation owns its whole flow |
| OAuth helper | One shared helper crate (generic PKCE and loopback code only) |
| UI to core | Message bus (commands, queries, events) |
| Dependencies | Use existing crates rather than reinventing |
| Platforms | Linux first, all OSes eventually |
| Passwords and keys | Argon2id (parameters configurable, tuned by performance tests), XChaCha20-Poly1305, HKDF-SHA256, STREAM segments, 256-bit recovery keys in a human-friendly Base32 form |
| Segment size | Configurable parameter |
| Serialization | CBOR, compressed with zstd |
| Compaction | Triggered by change-record count and by age (both configurable); 3 snapshots kept |
| Transport | 8 MiB pieces, 3 concurrent transfers per account (configurable) |
| Provider folder | One normal folder per Drive account (not `appDataFolder`) |
| Verification | At upload time, and when the user downloads or accesses a file; no scheduled background checks; must not block the user on large files |
| Concurrency | Earliest provider creation time wins, the loser rebases; 60-second polling |
| Master account move | No redirect marker; other devices ask the user to pick the new master |
| Logging | May include file IDs and virtual file names; never secrets |
| Tests | TDD; live Drive tests are optional and manual |
| Deliverable | This specification as a Markdown file |
| Specification content | No code: behavior and formats are described in tables and prose only |

---

## 3. Workspace and crates

### 3.1 Crates

| Crate | Responsibility | Depends on (workspace) |
|---|---|---|
| `unifs-types` | IDs, domain types, vault operation types, shared value types. No I/O. | none |
| `unifs-support` | `Clock`, `Rng`, error-kind trait, retry/backoff policy, configuration types | types |
| `unifs-protocol` | Message bus: commands, queries, events, DTOs, `CoreHandle` | types |
| `unifs-provider-api` | `ProviderFactory`, `StorageProvider`, `AuthHost`, provider types | types, support |
| `unifs-oauth-kit` | Generic PKCE, `state`, loopback listener, default browser launcher | support |
| `unifs-provider-gdrive` | Google Drive implementation and its complete OAuth flow | provider-api, oauth-kit |
| `unifs-provider-mock` | In-memory provider with fault injection | provider-api |
| `unifs-credstore` | `CredStore` trait and OS implementation (`keyring`) | support |
| `unifs-crypto` | Envelope, recovery keys, segmented container, key schedule | types, support |
| `unifs-vault` | Vault encoding and decoding, snapshots, change records, compaction logic | types, support, crypto |
| `unifs-db` | SQLite schema, queries, journal, apply `VaultOp`s, rebuild | types, support |
| `unifs-media` | Metadata extraction and thumbnails | types |
| `unifs-storage` | Placement, splitting, transport, upload and download pipelines | types, support, provider-api, crypto |
| `unifs-sync` | Revision protocol, polling, conflict detection, rebase | types, support, provider-api, vault |
| `unifs-vfs` | Virtual tree operations (produce `VaultOp`s) | types |
| `unifs-app` | Core runtime: wires everything, runs the tokio runtime, serves the bus | all engine crates, both providers |
| `unifs-ui-gpui` | GPUI user interface | **protocol, types only** |
| `unifs-desktop` | Binary and composition root: starts `unifs-app`, passes the handle to the UI | app, ui-gpui, gpui-kit (file dialogs), types, uuid |
| `unifs-testkit` | Provider contract suite, fixtures, fake clock and RNG (dev-dependency only) | as needed |

### 3.2 Dependency rules (enforced in CI)

1. No crate except `unifs-desktop` may depend on `unifs-ui-*`.
2. `unifs-ui-*` may depend only on `unifs-protocol` and `unifs-types`. Swapping the UI means writing a new `unifs-ui-*` crate and changing one line in `unifs-desktop`.
3. Engine crates never depend on a concrete provider. Only `unifs-app` knows `unifs-provider-gdrive` and `unifs-provider-mock`.
4. **Ports and adapters.** An engine crate declares the traits it needs from the outside (for example a placement store or a vault-object store). `unifs-app` supplies the adapters, usually backed by `unifs-db`. This keeps engine crates independent of each other and easy to test.
5. CI checks the rules with `cargo tree` assertions (or `cargo-deny` bans) and fails the build on violation.

### 3.3 External crates (initial list)

| Need | Crate |
|---|---|
| Async runtime, HTTP | `tokio`, `reqwest` (rustls) |
| Channels | `async-channel`, `async-broadcast`, `futures-channel` (runtime-agnostic) |
| Serialization | `serde`, `ciborium` (CBOR), `zstd` |
| Errors, logging | `thiserror`, `tracing`, `tracing-appender`, `tracing-subscriber` |
| SQLite | `rusqlite` (bundled, FTS5), `rusqlite_migration` |
| Credential store | `keyring` |
| Secrets in memory | `secrecy`, `zeroize` |
| OAuth | `oauth2`, `open` (browser), a minimal HTTP listener for the loopback |
| Crypto | `argon2`, `chacha20poly1305` (including its STREAM support), `hkdf`, `sha2`, `blake3`, `md-5` (provider MD5 checksum computed by `unifs-provider-mock` and `unifs-storage`), `rand`/`getrandom` |
| Media | `image`, `kamadak-exif`, `mime_guess`/`infer`; ffmpeg (external) for video frames |
| Paths | `directories` |
| IDs, time | `uuid`, `time` or `chrono` |
| Unicode text (NFC validate) | `unicode-normalization` |
| Testing | `proptest`, `wiremock`, `cargo-nextest`, `cargo-fuzz`, `cargo-llvm-cov` |

---

## 4. Cross-cutting rules

### 4.1 Testability rules

1. **No crate reaches the outside world directly.** Time, randomness, network, filesystem, credential store and browser sit behind traits (`Clock`, `Rng`, `StorageProvider`, `CredStore`, `BrowserLauncher`) and are injected.
2. **Deterministic randomness exists only in tests.** Crypto functions take their RNG as a parameter. A fixed-seed RNG lives behind the `test-util` feature, which release builds never enable.
3. **Decision logic is pure.** Placement, migration planning, retry policy, rebase and journal transitions take the current state and an event as input and return the new state and the effects to perform, without doing any I/O themselves. They are therefore tested without I/O.
4. **Every state machine has crash points.** Each journaled step can be interrupted by a test, and the test asserts "resumes or rolls back, never loses data".
5. **No panicking error handling outside tests, and no unsafe code wherever it can be avoided.** Both are enforced by compiler and linter settings in CI.

### 4.2 TDD workflow

For each crate: write the failing test first (unit, then property, then integration), make it pass, refactor. Each roadmap phase in section 17 lists the first tests to write.

### 4.3 Error model

- One `thiserror` enum per crate. `anyhow` only in binaries and tests. A crate that implements a contract whose error type another crate defines reuses that type and defines none of its own (for example `unifs-provider-mock`).
- Every error maps to a stable **kind**: `Transient`, `RateLimited`, `AuthExpired`, `QuotaExceeded`, `NotFound`, `Integrity`, `Conflict`, `UserActionRequired`, `Bug`. Retry and user-prompt logic depends only on the kind.
- On the bus, errors travel as three fields: a stable code, the error kind, and a context. The context never contains raw provider text, tokens or secrets. The UI maps `code` to a localized message.

### 4.4 Logging

- `tracing`, structured, one span per `request_id`, written to a rotating local file.
- **Never logged:** passwords, keys, recovery keys, OAuth tokens, authorization codes, redirect URLs with codes, plaintext file contents.
- **May be logged:** file IDs, virtual file names, account IDs, revision numbers. Logs stay on the device.
- Secret types implement `Debug` as `[redacted]`.
- **Test:** a capturing subscriber runs the main flows and asserts that no secret value appears in any log line.

### 4.5 Configuration parameters

All values below are defaults loaded from a `config.toml` with in-code fallbacks. Items marked *initial* are starting defaults that the phase 2 benchmark confirms or adjusts; they are read from configuration, so adjusting them needs no design change.

| Parameter | Default | Notes |
|---|---|---|
| `argon2.memory_kib` | 65536 (*initial*) | Tuned by performance tests; stored in the envelope header |
| `argon2.iterations` | 3 (*initial*) | same |
| `argon2.parallelism` | 4 (*initial*) | same |
| `argon2.accept_memory_kib` | 19456 to 524288 | Header values outside the accepted range are rejected before any derivation |
| `argon2.accept_iterations` | 2 to 10 | same |
| `argon2.accept_parallelism` | 1 to 16 | same |
| `container.segment_size` | 1 MiB | Recorded per object; changing it never breaks old objects |
| `transport.piece_size` | 8 MiB | Rounded to the provider's piece alignment |
| `transport.concurrency_per_account` | 3 | |
| `transport.max_retries` | 5 | |
| `transport.backoff_base` / `backoff_cap` | 500 ms / 60 s | Exponential with full jitter |
| `placement.headroom` | 100 MiB per account | |
| `sync.poll_interval` | 60 s | |
| `orphan.safety_window` | 24 hours | Unreferenced objects younger than this are never reported as orphans |
| `compaction.max_records` | 100 | Compact when the log reaches this many records |
| `compaction.max_age` | 7 days | Compact when the newest snapshot is older and at least one record exists |
| `compaction.keep_snapshots` | 3 | |
| `compression.zstd_level` | 3 | Vault objects only, never file contents |
| `thumbnail.max_edge` | 160 px | Budget of at most 8 KiB per thumbnail (see 16, item 6) |
| `bus.progress_max_rate` | 10 events/s per request | Coalesced |
| `vault.decode_limit_bytes` | 128 MiB | Maximum decoded vault-object size; the same limit is enforced before encoding |
| `vault.object_limit_bytes` | 256 MiB | Maximum downloaded vault-object size |

### 4.6 Async runtime

`unifs-app` owns a tokio runtime and spawns all work on it. GPUI keeps its own executor. The two sides communicate only through the channels in `unifs-protocol`, which are runtime-agnostic. Nothing from tokio appears in the protocol types.

---

## 5. UI to core protocol (message bus)

### 5.1 Shape

| Direction | Kind | Behavior |
|---|---|---|
| UI to core | Command | Returns a request handle that carries the per-request event stream |
| UI to core | Query | Returns exactly one reply; read-only, served from SQLite |
| Core to UI | Event | Global broadcast of non-sensitive state changes |

- **Commands** change state: `ConnectAccount`, `DisconnectAccount`, `RemoveAccount`, `CreateVault`, `UnlockVault`, `UnlockWithRecoveryKey`, `ChangePassword`, `RegenerateRecoveryKeys`, `ConfirmRecoveryKeysSaved`, `RotateVaultKey`, `UploadFiles`, `DownloadFile`, `CreateFolder`, `Rename`, `Move`, `Delete`, `SetEncryptionDefault`, `CancelOperation`.
- **Queries** read: `ListFolder`, `GetFile`, `Search`, `ListAccounts`, `GetStorageStats`, `GetRecoveryStatus`, `GetSettings`, `GetOperations`.
- **Per-request events** (only for the caller): `Accepted`, `Progress`, `Completed(result)`, `Failed(error)`. Results that carry secrets, such as the new recovery keys, travel **only** on this stream.
- **Global events** (broadcast to every subscriber, never sensitive): `SyncStateChanged`, `AccountStatusChanged`, `FileFlagged`, `RecoveryStatusChanged`, `VaultLocked`, `VaultUnlocked`, `OperationProgress`.

### 5.2 Rules

1. All messages are plain data types with `serde` derives (so a future IPC or daemon mode costs nothing). Secret-bearing commands are not serialized until such a mode exists.
2. Secrets cross the bus as `SecretString` and are zeroized after use.
3. Every command carries a `request_id` (UUID). Commands are idempotent per `request_id`. Mutating command identifiers are recorded in SQLite on completion; a replay after a restart is refused with `app.operation.finished` rather than re-executed.
4. The core handle is defined in `unifs-protocol` and contains only channel endpoints. `unifs-desktop` creates it by starting the core with the loaded configuration and passes it to the UI.
5. Progress events are coalesced to `bus.progress_max_rate`.
6. The protocol carries a version number. Every message type has a serialization round-trip test.

### 5.3 Message structure

| Message | Contents |
|---|---|
| Command envelope | Request ID (UUID) and the command |
| Query envelope | The query and a one-shot reply channel |
| Core handle | Command sender, query sender and the global event receiver; nothing else |
| Create vault (command) | Password (secret) and the default file-encryption setting |
| Unlock vault (command) | Password (secret) |
| Upload files (command) | Parent folder ID, list of local paths, optional per-upload encryption override |

The exact fields of the remaining commands, queries and events follow the lists in 5.1 and are fixed by the protocol crate's tests, written first.

---

## 6. Provider abstraction

### 6.1 Provider contract (`unifs-provider-api`)

The contract has two parts that separate "how an account is connected" from "what a connected account can do". Credentials are an **opaque blob** to the core, so token formats stay inside the provider.

**Provider factory** (one per provider kind)

| Operation | Behavior |
|---|---|
| Identify | Returns the provider's identifier |
| Authorize | Runs the entire authorization flow using the services lent by the core (below). Everything provider-specific happens inside. Returns the connected account: a display identifier (for example the email), the opaque credentials that the core keeps in the credential store, and a working storage provider |
| Restore | Rebuilds a working storage provider from previously saved credentials |

**Services lent to a provider during authorization**

| Service | Purpose |
|---|---|
| Open a URL in the system browser | Starts the consent step |
| Cancellation signal | Lets the user abort a pending flow |
| Clock | Time source, replaceable in tests |

The provider owns its own HTTP client; the core supplies none.

**Storage provider** (one instance per connected account)

| Operation | Behavior |
|---|---|
| Capabilities | Reports the piece alignment, the checksum algorithm and whether range reads are supported |
| Account info | Display identifier and quota (the total may be unknown) |
| Ensure location | Makes sure the managed location for a location kind exists and returns its identifier |
| Begin upload | Starts a resumable upload of a known size and name into a location; returns an upload session |
| Resume upload | Reopens an upload session from a saved token |
| Download | Streams an object, optionally a byte range |
| Stat | Returns an object's information, or reports that it is absent |
| Find by name | Returns every object with that name in a location (names may repeat) |
| List | Lists the objects in a location, page by page |
| Delete | Permanent deletion |
| Revoke | Revokes authorization at the provider |

**Location kinds.** *Data* holds file parts, *Vault* holds the vault objects and the envelope, *Recovery* holds the five recovery copies. Each maps to a folder under the account's managed folder. Non-master accounts use only *Data*.

**Object information.** Identifier, name, size, creation time (assigned by the provider and used for conflict ordering), modification time, and an optional provider checksum (for Drive: MD5).

**Upload session**

| Operation | Behavior |
|---|---|
| Token | Returns a token that the journal persists so a crash can resume the upload |
| Confirmed offset | Asks the provider how many bytes it has durably received |
| Send piece | Sends the next piece |
| Finish | Completes the upload and returns the object information |

### 6.2 OAuth helper (`unifs-oauth-kit`)

The kit knows **no provider by name.** It offers only what RFC 7636 and RFC 8252 define:

- PKCE generation with the S256 method, using the injected random source.
- Generation and constant-time comparison of the `state` value.
- A loopback listener on 127.0.0.1 with a random port. It waits for the redirect (with a timeout and a cancellation signal), returns the authorization code, and serves a short "you can close this tab" page.
- A browser-launcher abstraction with a default implementation that opens the system browser.

A provider uses the kit like a library and keeps full control over endpoints, scopes, extra parameters, token exchange, refresh, revocation and error mapping. If Google changes anything, only `unifs-provider-gdrive` changes.

### 6.3 Google Drive implementation notes (`unifs-provider-gdrive`)

- **Scope:** `drive.file`. The app can access only files it created.
- **OAuth client identity is part of data compatibility.** Under `drive.file`, access to previously created objects belongs to the OAuth client ID. Changing the client ID in a later release would make existing vault objects invisible to the app. The client ID is therefore fixed for the life of the project. (Desktop clients carry a client secret that is not confidential; it is embedded.)
- **Testing-mode warning:** while the Google Cloud project is in "Testing" status, refresh tokens expire after 7 days. The project must be published before real use.
- **Flow:** installed-app flow, system browser, loopback redirect, PKCE S256, `access_type=offline`. Tokens are returned to the core as the opaque `Credentials` blob.
- **Managed folder:** one normal folder at the root of My Drive, containing subfolders for `Data`, `Vault` and `Recovery`. Folder names are configurable. Drive allows duplicate names, so find-by-name returns a list and callers handle more than one hit. The managed folder is found by name at the root, and when several folders or objects share a name, the earliest created one is used.
- **Quota:** `about.get` with `storageQuota`. `limit` can be absent (unlimited accounts), so remaining space may be unknown. `usage` includes Gmail and Photos, which matches blueprint 1.3.
- **Uploads:** resumable. Pieces must be multiples of 256 KiB except the last one (a piece alignment of 262,144 bytes, reported through the provider's capabilities). The total length is known up front, because the stored size is computable exactly (7.5). Resume by asking the session for the confirmed offset. Sessions expire after about a week; an expired session restarts the part.
- **Verification data:** after upload, read `md5Checksum`, `size`, `createdTime` and `modifiedTime` from the file resource and keep them in the part record.
- **Deletes:** permanent (`files.delete`), not trash, because trashed files still count against quota.
- **Errors:** HTTP 429 and rate-limit 403s map to `RateLimited`; Drive's daily upload cap maps to `QuotaExceeded` with a long retry-after; `invalid_grant` maps to `AuthExpired`.
- **Testing:** the crate's HTTP base URLs are configurable so `wiremock` can stand in for Google. Recorded responses (with secrets removed) form the fixtures.

### 6.4 Mock provider and contract suite

- `unifs-provider-mock` is in-memory and fully deterministic. Fault injection: fail after N bytes, return `RateLimited`, change quota, modify or delete an object externally, set creation times by hand, drop a resumable session.
- `unifs-testkit` contains a **provider contract suite**: one set of tests every `StorageProvider` must pass (upload/resume/download/range/stat/list/delete, creation-time reporting, duplicate names). It runs against the mock in CI, and against a real Drive account only when a developer runs it manually.

---

## 7. Cryptography (`unifs-crypto`)

### 7.1 Primitives

| Use | Primitive |
|---|---|
| Password to key | Argon2id (v1.3) |
| Key separation | HKDF-SHA256, a distinct `info` label per purpose |
| Authenticated encryption | XChaCha20-Poly1305 (24-byte random nonce, 16-byte tag) |
| Streaming | STREAM construction with a big-endian 32-bit segment counter and a 19-byte nonce prefix |
| Application hash | BLAKE3 over the stored bytes |
| Randomness | OS CSPRNG through an injected `Rng` |

### 7.2 Key schedule

| Purpose | Input | Derivation | Output |
|---|---|---|---|
| Envelope key | password, salt | Argon2id, then HKDF with `unifs/envelope/v1` | 32 bytes |
| Recovery lookup ID | recovery key | HKDF with `unifs/recovery/lookup/v1` | 16 bytes (hex = object name) |
| Recovery copy key | recovery key | HKDF with `unifs/recovery/enc/v1` | 32 bytes |
| Per-file key | File Key, file ID, key version | HKDF, salt = file ID, info = `unifs/file/v1` + version | 32 bytes |
| Vault objects | Vault Key | used directly; the container header is AAD | n/a |

The recovery key is already 256 random bits, so a fast HKDF is sufficient and no password hash is applied to it. Lookup ID and encryption key are independent by construction.

### 7.3 Envelope format

Fixed binary header, then the encrypted body.

| Field | Size | Notes |
|---|---|---|
| magic | 4 | `UNFE` |
| format version | 2 | |
| revision | 8 | big-endian |
| KDF id | 1 | 1 = Argon2id v1.3 |
| memory (KiB) / iterations / parallelism | 4 / 4 / 4 | checked against the accepted ranges before use |
| salt | 16 | random |
| body nonce | 24 | random |
| **body** | variable | XChaCha20-Poly1305 over CBOR, AAD = all header bytes above |

Body (CBOR): two lists, one of Vault Keys and one of File Keys, each entry holding a version and a key. Both are **lists from day one**: Vault Key rotation needs two Vault Keys at once (blueprint 4.8), and future File Key versioning (blueprint 23) then needs no format change. In this release `file_keys` has exactly one entry.

### 7.4 Recovery keys

- Payload: 1 version byte + 32 random bytes + 2-byte checksum (first two bytes of BLAKE3 over the first 33 bytes) = 35 bytes = 280 bits.
- Encoding: Crockford Base32, which gives exactly 56 characters, shown in 14 groups of 4 separated by dashes. Input is case-insensitive and tolerant of `O/0` and `I/L/1` confusion.
- A mistyped key is rejected locally through the checksum, before any network request.
- Each recovery copy is an object whose body is the same CBOR key lists as the envelope body, encrypted with the recovery copy key, with a small authenticated header (magic `UNFR`, format version).
- The object name is the hex lookup ID. Lookup is a find-by-name in the Recovery location; zero hits means the key is invalid or already used.

### 7.5 Segmented container

One container format is used for **file contents, vault snapshots and change records.** There is no second "small file" format: an object smaller than one segment is simply a container with one final segment, at a cost of 16 bytes of tag.

Header (plaintext, authenticated as AAD of every segment):

| Field | Size | Notes |
|---|---|---|
| magic | 4 | `UNFC` |
| container version | 1 | |
| content type | 1 | 1 file, 2 snapshot, 3 change record |
| key version | 4 | which key in the envelope lists decrypts this object |
| segment size | 4 | plaintext bytes per segment |
| binding id | 16 | file ID, or vault ID |
| binding number | 8 | 0 for files, the revision for vault objects (prevents swapping objects) |
| stream nonce prefix | 19 | random |

Rules:
- Each segment is encrypted with the STREAM counter. The last segment carries the "last" flag, so truncation is detected.
- Exact stored size: the fixed header (57 bytes), plus the plaintext size, plus 16 bytes for every segment. The segment count is the plaintext size divided by the segment size, rounded up, and never less than one. Placement uses this exact value.
- Encrypt first, then split into parts. Part boundaries do not need to align to segment boundaries.
- Partial reads: a reader fetches the segments covering the requested range (the first one is the start offset divided by the segment size, rounded down) and verifies only those.
- Vault objects are compressed with zstd **before** encryption; file contents are never compressed.

### 7.6 Hashing

- **Provider checksum** (Drive: MD5): cheap metadata comparison at access time. Not a tamper defense.
- **Application hash** (BLAKE3): computed incrementally while streaming, over the **stored** bytes (ciphertext for encrypted files). Recorded per part and per file. For encrypted files, integrity can be verified without decrypting.

### 7.7 Keys in memory and in the credential store

- After the first unlock, the unwrapped keys (the two lists with versions) are stored as one CBOR blob in the OS credential store under `unifs/<vault_id>/keys`. OAuth credentials are stored under `unifs/<vault_id>/oauth/<account_id>`.
- For each operation, keys are loaded into `Secret` wrappers, used, and zeroized on drop. Keys never enter SQLite, logs, config files or the vault.
- If no credential store is available (for example minimal Linux desktops without a Secret Service), the app falls back to the "password at every launch" mode from blueprint 4.3, keeps keys only in memory for the session, and tells the user why.
- Credential-store entries stay small, because some platforms limit entry size.

### 7.8 Journaled key operations

**Password change:** `Started → NewEnvelopeUploaded → Done`. A revision conflict re-reads and retries.

**Vault Key rotation** (blueprint 4.8):
`Started → DualKeyEnvelopeUploaded → NewSnapshotWritten → OldKeyObjectsRemoved → SingleKeyEnvelopeUploaded → RecoverySetReplaced → Done`.
After a crash, the journal resumes from the last completed state. The new Vault Key is never stored in the journal; a resume reads it from the dual-key envelope. Old-key objects (older snapshots, change records, backup copy) are **deleted** rather than re-encrypted, so snapshot retention restarts from one snapshot.

**Recovery-set replacement** (blueprint 4.7):
`Generated → NewCopiesUploaded → EnvelopeUploaded (if the operation changes it) → UserConfirmed → OldCopiesDeleted → Done`.
The journal stores the new and previous lookup IDs, **never the recovery keys.** `RegenerateRecoveryKeys` and `UnlockWithRecoveryKey` upload the new copies, stop at `NewCopiesUploaded`, and return the new keys. `ConfirmRecoveryKeysSaved` moves the journal to `UserConfirmed`, deletes the previous set by its stored lookup IDs, and finishes. A crash before confirmation rolls back: the new copies are deleted and the old set still works.

---

## 8. Vault (`unifs-vault`)

### 8.1 Cloud layout (master account, `Vault` location; copied to the backup location when configured)

| Object | Name | Content |
|---|---|---|
| Envelope | `envelope-<revision, 20 digits>` | Envelope format (7.3), the only object type that is not a container. Each revision is its own object; only the latest revision is kept (older ones are deleted after the new one is confirmed) |
| Snapshot | `snapshot-<revision, 20 digits>` | Container, type 2: full vault state at that revision |
| Change record | `change-<revision, 20 digits>-<8 random hex>` | Container, type 3: one revision |

Vault objects use structured names (not random ones) because a new device must be able to find the latest envelope and snapshot without any key. These names reveal only revision numbers, which the object timestamps already reveal. File parts keep random 128-bit hex names (blueprint 7.2).

### 8.2 Encoding

CBOR through `serde`, then zstd, then the container. Self-describing CBOR means optional fields can be added without breaking old vaults.

**Snapshot payload:** vault ID, format version, revision, key version, creation time, the accounts, the nodes (including the low-resolution thumbnails), the parts, the storage configuration, and the pending long-running operations.

**Change record payload:** vault ID, revision, the base revision it builds on, the device ID, creation time, and the ordered list of vault operations.

### 8.3 `VaultOp` (defined in `unifs-types`)

`AccountAdded/Updated/Removed`, `NodeCreated/Updated/Moved/Deleted`, `PartsSet`, `ThumbnailSet`, `ConfigChanged`, `PendingOpSet/Cleared`, `RotationStarted/Finished`.

The central property test of the vault: replaying the change records over a snapshot always reproduces the live state.

### 8.4 Compaction

When the log reaches `compaction.max_records`, or the newest snapshot is older than `compaction.max_age` and at least one record exists, any device may write a new snapshot at the latest revision, verify it, then delete change records up to that revision and snapshots beyond `compaction.keep_snapshots`. Two devices compacting at the same time produce equivalent snapshots, and the duplicate is harmless.

### 8.5 Pending operations

The vault's `pending_ops` summary records only **long-running structural operations** (migrations, key rotation, recovery-set replacement, master move), because those must be recoverable on a new device. In-flight uploads live only in the local journal; objects orphaned by a lost journal are found by the orphan scan (11.5).

### 8.6 Backup location

The backup location is **optional**. Setup offers and recommends it but does not require it, and it can be enabled, changed or disabled later from the security settings.

- It is a second connected account (never the master account), with its own `Vault` and `Recovery` locations.
- After every committed revision, compaction and recovery-set replacement, the same objects are mirrored there: the latest envelope, the recovery copies, the snapshots and the change records.
- Mirroring happens after the master commit and never blocks it. A failed mirror is retried and shown as a "backup behind" status. The master stays the source of truth.
- Recovery (new device, missing envelope, corrupt snapshot) reads the master first and falls back to the backup.
- Enabling it copies the current state. Disabling it deletes the mirrored objects from that account after the user confirms.
- Vault Key rotation and recovery-set replacement apply to the backup with the same ordering rules as for the master.

---

## 9. Local database (`unifs-db`)

`rusqlite`, WAL mode, one writer through a dedicated DB thread, FTS5 for search. In-memory databases are used in tests. The path comes from `directories`. The database is a rebuildable projection: an incompatible schema change may simply bump the schema version and rebuild from the vault.

### 9.1 Schema

| Table | Key | Columns |
|---|---|---|
| meta | key | value (schema version, vault ID, device ID, local revision) |
| accounts | account ID | provider, display identifier, status, role, total and used capacity, provider-specific references |
| nodes | node ID | parent (refers to another node), kind (file or folder), name, created, modified, MIME type, size, stored size, encryption mode, key version, provider hash, application hash, status, media metadata, thumbnail reference |
| parts | file ID and part index | offset, length, account ID, provider object ID, object name, provider hash, application hash, provider modification time recorded at upload, status |
| journal | operation ID | kind, state, payload, created, updated |
| reservations | transaction ID and account ID | reserved bytes |
| command_results | request ID | completion timestamp |
| sync_state | key | value (remote revision, last poll, envelope revision) |
| names index | n/a | Full-text (FTS5) index over node names |

Constraints: a node's kind is either file or folder; a node's parent must exist; parts belong to file nodes only.

Thumbnails are image files in the cache directory; `thumb_ref` points to them. The authoritative copy is in the vault.

### 9.2 Rules

- All writes go through the journal first (blueprint 10.2). `apply(VaultOp)` is the only way the projection changes.
- **Rebuild:** empty database, load the latest valid snapshot, replay the change records, restore thumbnails into the cache.
- The device ID (random UUID) is created on first run and kept in `meta`.

---

## 10. Storage engine (`unifs-storage`)

### 10.1 Placement (pure function)

Inputs: the stored size, and the accounts with their free space (remaining quota, minus reservations, minus the headroom), in a deterministic order (priority, then account ID).

1. If some accounts fit the whole file, choose the **smallest free space that still fits** (ties broken by the deterministic order).
2. Otherwise split: fill the account with the most free space first, then the next, minimizing the number of parts. Offsets are assigned sequentially.
3. If total free space is not enough, return `InsufficientSpace`.

Only accounts with status `active` take part. Quota is re-read right before placement, and reservations are written to the journal in the same step.

Property tests: parts always sum to the stored size; no part exceeds its account's free space; a file is split only when no single account fits; the result is deterministic.

### 10.2 Upload (journaled)

`Planned → Reserved → Uploading(part i) → PartsVerified → VaultCommitInFlight → VaultCommitted → Complete`

1. Extract metadata and generate the thumbnail (`unifs-media`).
2. Derive the per-file key, encrypt as a stream if the mode is encrypted.
3. Place, reserve, write the journal.
4. For each part, begin a provider upload with a fresh random name, stream pieces (`transport.piece_size`, concurrency per account), persist the upload token so a crash resumes from the confirmed offset.
5. **Upload-time verification:** compare the provider's reported checksum and size with what was computed while streaming. No download is needed.
6. Persist `VaultCommitInFlight` with the change-record name, commit the change record (file, parts, thumbnail), then sync.
7. Only a winning record reaches `VaultCommitted`; release reservations and mark complete after that.

Rollback before `VaultCommitInFlight`: delete the uploaded parts, release reservations. At `VaultCommitInFlight`, resolve the outcome by listing the log for the stored record name: the winning record rolls forward (apply it when needed), an absent or losing record rolls back. After a winning `VaultCommitted`, the operation only rolls forward. Mirroring and compaction run after the journal reaches `VaultCommitted`, not between the record upload and that point.

### 10.3 Download and access-time verification

The check happens **during** the transfer, never as a separate pass:

1. Look up parts; make sure the accounts are usable.
2. Ask the provider for each part's information and compare provider checksum, size and modified time with the recorded values. A mismatch flags the file before any data transfers.
3. Stream the parts in order from the provider. Encrypted files: every segment is authenticated as it is decrypted. Unencrypted files: BLAKE3 is computed incrementally and compared at the end.
4. Partial reads verify only the segments (or ranges) actually read.
5. On failure, mark the file `flagged`, emit `FileFlagged`, never delete or repair.

### 10.4 Retry policy

A pure function of the error kind and attempt number: `Transient` and `RateLimited` retry with exponential backoff and full jitter up to `transport.max_retries`; `AuthExpired` surfaces `UserActionRequired`; `QuotaExceeded` waits for the advertised retry-after or fails the part; `Integrity` and `Conflict` never retry blindly.

### 10.5 Reservations

Stored in SQLite, written in the same transaction as the journal entry, released on commit or rollback. On startup the journal is scanned, and reservations that belong to no live transaction are released.

### 10.6 Delete

Deleting is permanent in the first release: there is no recycle bin, and the interface asks for confirmation. Deleting a folder deletes everything beneath it.

Journaled steps: `Planned → MarkedDeleting → PartsDeleted → NodeRemoved → Done`.

1. Commit a change record that sets the file (or the whole subtree) to the `deleting` status. It disappears from the tree on every device.
2. Delete each part from its provider permanently. An object that is already missing counts as deleted, so the step is idempotent.
3. Commit a change record that removes the file and part records. The freed space becomes available again once the provider confirms the deletions.

After step 1 the operation only rolls forward. If an account is unreachable, its parts stay pending, the file stays hidden as `deleting`, and the deletion resumes when the account returns.

---

## 11. Synchronization (`unifs-sync`)

Google Drive offers no compare-and-swap, so concurrency is handled with an append-only log and a deterministic tie-break.

### 11.1 Commit protocol

1. Read the envelope revision and the log. Build the change record for `base_revision + 1`.
2. Upload `change-<rev>-<random>`.
3. List the log again. If more than one record claims this revision, the one with the **earliest provider `created` time** wins (tie: the lexicographically smaller random suffix).
4. The loser deletes its own record, applies the winner, **rebases** its ops and retries.
5. **Commit verification:** after the upload, re-read the envelope. If the key version changed (a rotation finished in between), re-encrypt the record under the current Vault Key and re-upload.

### 11.2 Rebase rules

| Situation | Result |
|---|---|
| Ops touch different nodes | Merged automatically |
| Both sides changed the same node (rename, move, delete) | Conflict shown to the user |
| Move into a folder the other side deleted | Conflict shown to the user |
| Same name in the same folder | The later change gets a numeric suffix before the extension (name (2).ext, name (3).ext, and so on) |

### 11.3 Envelope

Same approach as the change log. Each envelope revision is its own object, with the revision in the authenticated header and in the object name. If two devices create the same revision, the earliest provider creation time wins and the loser re-reads and retries on top of the winner (blueprint 4.4). The previous revision is deleted only after the new one is confirmed, so a crash never leaves the vault without an envelope.

### 11.4 Polling and unexpected state

- Poll interval `sync.poll_interval`, and also right before and after every commit.
- Devices apply the earliest record per revision. If an earlier-created record for an already applied revision appears later (rare listing delay), the device rebuilds its projection from the last snapshot and the log. The projection is disposable, so this is always safe.
- **Rotation guard:** a rotation starts only if the vault's `pending_ops` show nothing from other devices. Rotation writes `RotationStarted` to the log; other devices pause on seeing it and resume after `RotationFinished`, then ask for the password once.

### 11.5 Orphan scan

On startup after a lost journal, and on user request, list the `Data` location and compare with the vault's parts. Unreferenced objects older than a safety window are reported and can be deleted by the user. Nothing is deleted automatically.

---

## 12. Account lifecycle

### 12.1 Disconnect

Revoke local authorization, delete local credentials, keep the account's vault records, mark it `disconnected`. Never deletes remote data.

### 12.2 Removal and migration

Per part: `Planned → Reserved → Copied → Verified → Committed → OldDeleted → Done`.

- Planning is a pure step that takes the affected parts and the remaining accounts and returns either a migration plan or "insufficient space". It reuses the placement code and may split a part when no single account has a large enough free block.
- Every step is idempotent and journaled. Before `Committed`, rollback deletes only the new copies. After `Committed`, only roll forward. Old objects are deleted only after the new revision is committed and synced.
- One removal at a time. The user may cancel any time before `Committed`.
- Migration verifies everything it moves; that counts as an access.

### 12.3 Master account move

Copy snapshots, change log, envelope and recovery copies **as they are** (the app does not hold the recovery keys), verify, commit the new account roles, then delete from the old account. There is **no redirect marker**: a second device that finds its master gone asks the user to choose the new master account.

### 12.4 Device recovery (technical flow for blueprint 13)

- **Password path:** the user connects the account that holds the vault. The app finds the managed folder by name, lists the `Vault` location, takes the envelope with the **highest revision** (earliest created if equal), reads the header, checks the Argon2id parameters against the accepted ranges, derives the key and decrypts. If the account holds no vault, the app says so and the user may try the backup account.
- **Recovery key path:** the app checks the key's checksum locally, computes the lookup ID, and looks it up in the `Recovery` location. No copy means the key is invalid or already used.
- **Rebuild:** the app takes the latest snapshot, applies the change records with higher revisions, verifies every container, and rebuilds the database and thumbnail cache. A snapshot or record that fails authentication makes the app fall back to the previous snapshot (blueprint 13.4) and report the lost revisions.
- **Afterwards:** the new device creates its own device ID, reconciles the pending operations found in the vault, asks the user to reconnect the remaining accounts, and checks that every stored part still exists using provider metadata only (no content is downloaded).

---

## 13. Platform notes

- Linux first. GPUI, the credential store (Secret Service) and file dialogs are the OS-specific parts; each sits behind an adapter with `cfg` gating.
- CI runs the full test suite on Linux, macOS and Windows from the first commit, even while only Linux is polished.
- Paths come from `directories`. File names inside the vault are UTF-8 virtual names and are never used as local or cloud paths directly.

---

## 14. Testing strategy

| Layer | What | Tools |
|---|---|---|
| Unit | Pure functions: placement, retry, rebase, state-machine transitions, encoders | built-in, `nextest` |
| Property | Encrypt/decrypt round trips, log replay over a snapshot equals the live state, placement invariants, rebase commutativity | `proptest` |
| Known-answer | Crypto test vectors; golden files for envelope, container and vault formats so an accidental format change fails | fixtures in repo |
| Integration | Full flows against the mock provider, in-memory SQLite, `wiremock` for OAuth and Drive HTTP | `wiremock` |
| Crash injection | An interruption between every pair of journal states, for every operation kind | custom harness in `unifs-testkit` |
| Fuzzing | Envelope header, container, vault decoder (all parse bytes from the cloud, which is untrusted) | `cargo-fuzz` |
| Security | Log-capture test for secret leakage; header-bounds tests for Argon2 parameters; tamper tests for every authenticated object | custom |
| Contract | Provider contract suite against the mock (CI) and real Drive (manual, optional) | `unifs-testkit` |
| Headless app | Whole core driven through the message bus without any UI | `unifs-app` tests |

CI on three OSes: `fmt`, `clippy -D warnings`, `nextest`, `cargo-deny`, `cargo-audit`, coverage via `cargo-llvm-cov`. Starting floor: roughly 85% line coverage on core crates (treated as a floor, not a goal). CI never uses real provider credentials.

---

## 15. Blueprint amendments

Applied in blueprint v2.2.

| Blueprint section | Change |
|---|---|
| 1.2 (principle 2), 7.2 | File parts keep random opaque names. Vault objects (envelope, snapshots, change records) carry structural names with a revision number, so a new device can find them without any key. Recovery copies are named by their derived lookup ID. |
| 3.4, 4.8, 11.1 | Vault Key rotation deletes the old-key snapshots, change records and backup copy instead of re-encrypting them. |
| 3.7 | Delete is permanent in the first release: the file leaves the tree and its cloud objects are deleted. There is no recycle bin. |
| 4.2 | The authenticated header detects modification only. Rollback to an older valid envelope is not detected in this release. Each envelope revision is its own object. |
| 6.3 | The vault's transaction records hold long-running structural operations only. In-flight uploads live in the local journal, and objects orphaned by a lost journal are found by an orphan scan. |
| 13.1 (step 11), 17.5 | After recovery, existence is checked from provider metadata with no content download. The "integrity verification" action is removed from vault management in the first release. |
| 14.1, 14.2 | Routine checks means the metadata comparison at access time. Verification happens at upload and at download or access, with no scheduled checks. |
| 17.1 | The flagged-files list shows only files found flagged at upload or access time. |
| 22 | Add: files changed or deleted in the provider are noticed only when used. Add: envelope rollback is not detected. Add: the OAuth client ID must never change. Add: snapshot size grows with the number of thumbnails. Add: delete is permanent. |
| 24.2 | The backup location is optional. |

---

## 16. Resolved design choices

Choices made while writing this specification so that no question is left open for development. Each follows from the decisions in section 2. Changing one later is a specification change, not a bug fix.

| # | Topic | Decision |
|---|---|---|
| 1 | Container format | One container for file contents, snapshots and change records. A file smaller than one segment is a single-segment container, so there is one code path and no size threshold. |
| 2 | Rollback | Not detected in this release. The key version in each file's metadata selects the key and gives no protection against an old envelope being put back. Documented as a known limitation. |
| 3 | Vault object names | Structural names with a revision number (8.1). Only file parts use random names. |
| 4 | Envelope storage | One object per revision, using the same earliest-creation-wins rule as the change log, because Drive has no compare-and-swap (11.3). |
| 5 | In-flight uploads | Kept in the local journal only. Orphans left by a lost journal are found by the orphan scan (11.5). |
| 6 | Thumbnails | Stored inline in snapshots, at most 160 px on the long edge and 8 KiB each. A library of 100,000 images adds about 800 MB to every snapshot and every compaction re-uploads it, so the first release targets modest libraries. The upgrade path is separate thumbnail packs referenced by the snapshot, which CBOR makes a compatible change. Documented as a known limitation. |
| 7 | Key rotation | Deletes old-key objects instead of re-encrypting them, so snapshot retention restarts at one snapshot. |
| 8 | Name collisions | During rebase the later change receives a numeric suffix before the extension. |
| 9 | Secret results | Results that carry secrets, such as new recovery keys, travel only on the per-request event stream, never on the global broadcast. |
| 10 | Argon2id | The defaults and accepted bounds in 4.5. The phase 2 benchmark on the reference machine confirms them, aiming for roughly 0.5 to 1 second per derivation. |
| 11 | Headroom | 100 MiB per account. |
| 12 | Rotation guard | A rotation starts only when the vault's pending operations show nothing from other devices. |
| 13 | Backup location | Optional, always a second account, mirrored after each master commit without blocking it (8.6). |
| 14 | Delete | Permanent, journaled, no recycle bin in the first release (10.6). |
| 15 | Duplicate names at the provider | The earliest created object or folder wins (6.3). |
| 16 | Envelope selection on recovery | The highest revision wins, earliest created if equal (12.4). |

---

## 17. Build order

Each phase starts with failing tests. This mirrors blueprint section 20.

| Phase | Crates | First tests |
|---|---|---|
| 0 Workspace | all (empty), CI | Dependency-rule checks, three-OS CI, lint gates |
| 1 Foundation | `types`, `support`, `provider-api`, `provider-mock`, `testkit` | Provider contract suite against the mock |
| 1b Accounts | `oauth-kit`, `provider-gdrive`, `credstore` | PKCE vectors, loopback with `wiremock`, token refresh, error mapping |
| 2 Keys and encryption | `crypto` | Known-answer vectors, Argon2id benchmark to confirm the defaults, envelope golden files, recovery-key encoding round trips, container round trips and truncation, tamper tests, fuzz targets |
| 3 Vault and database | `vault`, `db` | log replay over a snapshot equals the live state, rebuild equals live projection, golden vault files, journal crash points |
| 4 Storage engine | `storage`, `media` | Placement properties, upload crash points, resume from confirmed offset, access-time verification |
| 5 Virtual filesystem | `vfs` | Tree operations produce correct `VaultOp`s, search |
| 6 Synchronization | `sync` | Same-revision conflict with controlled creation times, rebase rules, polling, compaction, rotation guard |
| 7 Account lifecycle | `app` (flows) | Migration crash points, master move, device recovery with password and recovery key |
| 8 User interface | `protocol`, `ui-gpui`, `desktop` | Serde round trips, headless bus tests, then the GPUI screens |
| 9 Reliability | all | Large-file and interrupted-transfer tests, concurrent-device tests, vault-corruption tests, security review |

`protocol` and its headless tests can start as early as phase 1, because the UI contract is useful to freeze early.

### Before the first line of code

1. **Google Cloud project:** create it, enable the Drive API, configure the consent screen with the `drive.file` scope, and create a Desktop OAuth client. Keep the project in Testing status during development (refresh tokens expire after 7 days there) and publish it before real use. The client ID is permanent (6.3).
2. **Repository:** create the workspace with every crate in 3.1 as an empty crate, plus the CI from section 14 and the dependency-rule checks from 3.2.
3. **Reference machine:** pick the machine used for the Argon2id benchmark in phase 2 and record its specification next to the chosen parameters.
4. **Dependency pinning:** commit the lockfile and pin exact versions. Upgrade GPUI deliberately, as its own task, because it changes quickly.

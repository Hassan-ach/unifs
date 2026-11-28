# unifs-app

Crate specification for the headless core runtime: the composition root that wires every engine crate, owns the tokio runtime and background tasks, creates the `unifs-protocol` `CoreHandle`, and serves every command and query through the message bus. Companion to technical-spec.md sections 3.1, 3.2, 3.3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 14 and 17 phase 7, and blueprint.md sections 3, 4, 6, 8, 9, 10, 11, 12, 13, 17 and 18.

---

## 1. Purpose and boundaries

### 1.1 What this crate does

- Builds the real dependency graph: types, support, protocol, provider API, OAuth kit, Google Drive, mock provider, credential store, crypto, vault, database, media, storage, sync and virtual filesystem.
- Owns one tokio runtime, the command and query endpoints, the global event broadcast and the background synchronization task.
- Creates the protocol `CoreHandle` and returns it to the caller. The desktop composition root passes that handle to the UI; the UI never sees an engine type.
- Executes all seventeen commands and all eight queries defined by `unifs-protocol`. Every command runs a coherent flow or returns a stable, documented error for a genuinely unavailable adapter.
- Implements ordered flows for account connection, vault creation, unlock, recovery unlock, password change, recovery-set regeneration, vault-key rotation, upload, download, delete, folder creation, rename, move, search and the query surface.
- Bridges every engine error into the protocol `ErrorDto` with a stable code, the engine's stable kind and a typed, secret-free context.
- Loads and stores OAuth credentials and key blobs only through `CredStore`, and never writes a password, key, recovery key or token to a log.
- Accepts injected clock, randomness, browser, local file system, credential store, provider factory, configuration and database location.

### 1.2 What this crate must never do

- Depend on `unifs-ui-gpui`, GPUI or any user-interface type.
- Leak a tokio, channel, database, provider or other runtime type into `unifs-protocol`, `unifs-vault`, `unifs-db`, `unifs-storage` or `unifs-sync` public APIs.
- Implement provider wire behavior, vault encoding, crypto formats, SQLite schema or sync policy. Those belong to the engine crates. This crate composes and adapts only.
- Place a secret in a global event, an error context, a log line or a `Debug` rendering.
- Store password, key material or OAuth credentials in SQLite, configuration, a fixture or the vault.
- Add an unapproved dependency.
- Panic, use `unsafe`, `unwrap` or `expect` outside tests, or leave a command returning an "unimplemented" placeholder in a released state.

---

## 2. Place in the workspace

### 2.1 Dependencies

| Direction | Crate | What crosses the boundary |
| --- | --- | --- |
| Depends on (workspace) | `unifs-types` | Identifiers, records, operations, error kinds |
| | `unifs-support` | `Clock`, `Rng`, `AppConfig`, retry policy |
| | `unifs-protocol` | Commands, queries, results, events, `CoreHandle`, `ErrorDto` |
| | `unifs-provider-api` | Factory, storage provider, auth host, credentials |
| | `unifs-oauth-kit` | Default browser launcher adapter |
| | `unifs-provider-gdrive` | Production Google Drive factory |
| | `unifs-provider-mock` | Deterministic factory in tests |
| | `unifs-credstore` | Credential slots and in-memory store in tests |
| | `unifs-crypto` | Envelope, recovery copies, keys, container transform, journals |
| | `unifs-vault` | Names, stored objects, replay, compaction and mirror plans |
| | `unifs-db` | Projection, journal, reservations, rebuild and search |
| | `unifs-media` | MIME detection, probe and thumbnails |
| | `unifs-storage` | Placement, upload, download, delete and their ports |
| | `unifs-sync` | Change records, races, rebase, polling and projection |
| | `unifs-vfs` | Virtual tree mutations and queries |
| | `unifs-testkit` | Dev-dependency only: manual clock and fixed-seed RNG |
| Depended on by | `unifs-desktop` | Starts the core and consumes `CoreHandle` |
| Must not be depended on by | every engine crate | The app is the top of the engine graph |

### 2.2 Dependency rules

- No engine crate depends on this crate.
- The app is the only crate that knows `unifs-provider-gdrive` and `unifs-provider-mock`.
- The dependency-rule script permits the app to depend on engine crates and forbids any engine crate from depending on a concrete provider.
- `unifs-testkit` appears only under `dev-dependencies`.

### 2.3 Parent document sections

| Section | Role in this spec |
| --- | --- |
| technical-spec.md 3.1, 3.2 | Composition root, ports and adapters, UI isolation |
| technical-spec.md 3.3 | Approved external crates |
| technical-spec.md 4 | Injected time and randomness, error model, logging, configuration, runtime ownership |
| technical-spec.md 5 | Commands, queries, per-request and global events |
| technical-spec.md 6 | Provider factory, storage provider, auth host |
| technical-spec.md 7 | Envelope, recovery, container, key journals, credential store |
| technical-spec.md 8 | Vault objects, revisions, compaction, pending operations |
| technical-spec.md 9 | SQLite projection, journal, rebuild |
| technical-spec.md 10 | Placement, journaled upload and download, verification, delete |
| technical-spec.md 11 | Commit protocol, polling, rebase, rotation guard |
| technical-spec.md 12 | Disconnect, removal, master move, device recovery |
| technical-spec.md 14 | Test layers and coverage floor |
| technical-spec.md 17 phase 7 | Account lifecycle and recovery flows |
| blueprint.md 4, 13, 17, 18 | Keys, recovery, settings and first-release requirements |

Out of scope: GPUI rendering, the desktop binary, virtual-drive mounting, a daemon transport, live Google credentials and manual Drive tests.

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| Core | The headless runtime built by this crate. |
| Composition root | The builder that constructs adapters and starts the core. |
| Command | A state-changing request from the protocol bus. |
| Query | A read-only request answered from SQLite. |
| Operation | One submitted command tracked by request identifier, with state and progress. |
| Session | The unlocked vault state, its envelope revision and its cached locations. |
| Master account | The account that holds the vault, envelope and recovery copies. |
| Vault object | Envelope, snapshot or change record stored in the Vault location. |
| Recovery copy | One object in the Recovery location named by a recovery lookup identifier. |
| Key blob | The CBOR encoding of the two versioned key lists, stored in `CredStore`. |
| Credential blob | The provider's opaque OAuth bytes, stored in `CredStore`. |
| Bootstrap slot | Temporary credential slot used before a vault identifier exists. |
| Commit | Prepare, upload, race-resolve and apply one change record. |
| Rebuild | Discard the projection and reconstruct it from a snapshot plus change records. |
| Port | A trait declared by this crate for the outside world: clock, RNG, browser, files, credential store, provider factory. |
| Adapter | A production implementation of a port: system clock, OS RNG, system browser, local files, keyring store, Google Drive factory. |

---

## 4. Public contract

All public types are reachable from the library root. The bus contract stays in `unifs-protocol`; this crate offers only construction, lifecycle and the ports needed to test the composition.

### 4.1 Builder and configuration

| Operation | Input | Output | Postconditions | Errors |
| --- | --- | --- | --- | --- |
| builder_new | none | Builder | All optional fields absent | — |
| with_config | `AppConfig` | Builder | Tuning values replace defaults | — |
| with_database_path | optional path | Builder | Absent path selects an in-memory database | — |
| with_cache_dir | path | Builder | Thumbnail cache location | — |
| with_provider_factory | shared factory | Builder | The factory used for every connect and restore | — |
| with_gdrive | client identifier, secret, folder names and endpoints | Builder | Constructs the production Google Drive factory | `app.config.gdrive` when the client identity is empty |
| with_credstore | shared credential store | Builder | The store used for every secret slot | — |
| with_clock | shared clock | Builder | Time source for every engine call | — |
| with_rng | shared RNG | Builder | Randomness for identifiers, names and crypto | — |
| with_files | shared local-file port | Builder | Upload source and download destination | — |
| with_browser | shared browser port | Builder | OAuth consent navigation | — |
| with_password_at_launch | boolean | Builder | Settings snapshot value | — |
| with_bus_capacity | command capacity, query capacity, event capacity | Builder | Channel sizes | `app.config.bus` when a capacity is zero |
| build | builder | Running core and `CoreHandle` | Runtime started, service task and sync task spawned; a missing factory is a valid launch that reports `app.config.gdrive_missing` on `ConnectAccount` | `app.database.open` on database failure, `app.runtime.start` on runtime failure |

Defaults: `AppConfig::defaults()`, in-memory database, a cache directory under the operating system temporary directory, a system clock, a system RNG, a system file adapter, a default browser launcher, the operating-system credential store on supported platforms (with `credstore_available=false` after a failed probe; tests inject the memory store) and a command capacity of 64, a query capacity of 64 and a global event capacity of 256.

A missing provider factory and a missing Google Drive client identity are valid launches. The core starts normally; `ConnectAccount` then fails with `app.config.gdrive_missing`. `app.config.provider` remains defined for callers that require a factory but is not a build error.

### 4.2 Core handle and lifetime

| Operation | Input | Output | Postconditions |
| --- | --- | --- | --- |
| start | builder | `UnifsApp` | The service loop and synchronization task are running |
| handle | `UnifsApp` reference | `CoreHandle` | A cloneable handle with the three protocol endpoints |
| protocol_version | `UnifsApp` reference | `ProtocolVersion` | Equals the protocol constant |
| recover_interrupted | `UnifsApp` reference | `RecoveryReport` | Rolls back pending uploads, resumes pending deletes, recovers pending relocations and sweeps orphan reservations |
| resume_rotation | `UnifsApp` reference, password secret | `CommandResult` | Resumes a pending persisted vault-key rotation and returns the new recovery set |
| backup_behind | `UnifsApp` reference | boolean | True when the latest backup mirror failed |
| shutdown | `UnifsApp` | none | Background tasks stop; endpoints close; runtime is shut down |
| drop | `UnifsApp` | none | Equivalent to shutdown |

`UnifsApp` owns the runtime. Dropping the last `UnifsApp` closes the core. `CoreHandle` clones never extend the runtime lifetime.

### 4.3 Test-only and adapter accessors

| Operation | Input | Output | Purpose |
| --- | --- | --- | --- |
| app_rng | shared RNG | `AppRng` | Adapter that implements `unifs_support::Rng` over a mutex |
| system_rng | none | `AppRng` | OS CSPRNG adapter |
| system_clock | none | `SystemClock` | UTC millisecond clock |
| system_files | none | `SystemFiles` | Local file adapter |
| recording_browser (dev) | none | browser and recorded URL list | OAuth host tests |
| memory_files (dev) | none | in-memory file adapter | Headless flows |

The last two are test utilities implemented in the integration tests, not in the production library.

### 4.4 Ports

| Port | Operations | Production adapter | Test adapter |
| --- | --- | --- | --- |
| `Clock` | now | `SystemClock` | `unifs-testkit::ManualClock` |
| `Rng` | fill bytes, next u64 | `AppRng` over OS entropy | `unifs-testkit::FixedSeedRng` |
| `Browser` | open URL | `SystemBrowser` over the OAuth kit launcher | recording browser |
| `LocalFiles` | read, write, ensure directory, open a read handle, open a write handle, size, rename, remove | `SystemFiles` | in-memory file map |
| `CredStore` | probe, store, load, delete | keyring adapter or explicit store | `MemoryCredStore` |
| `ProviderFactory` | identify, authorize, restore | `GDriveFactory` | `MockFactory` |

No engine crate learns about these adapters. The app passes trait objects across the boundary.

---

## 5. Command dispatch

### 5.1 Common behavior

1. The service loop receives one `CommandRequest`, classifies it by request identifier and starts one operation.
2. The per-request stream receives `Accepted` first, zero or more coalesced `Progress` events, then exactly one `Completed` or `Failed`.
3. A replay of an identifier never executes twice. A completed replay receives the cached terminal event. An in-flight replay attaches to the same terminal result through a watch channel.
4. The operation registry records pending, running, completed, failed and cancelled states and keeps the most recent 512 operations for `GetOperations`.
5. Every command runs inside a tracing span carrying only the request identifier and command kind.
6. A command that needs the vault and finds it locked returns `app.vault.locked` with kind `UserActionRequired` before doing any provider call.
7. Progress is coalesced with `bus.progress_max_rate` and mirrored to the global `OperationProgress` event.
8. Cancellation is cooperative: the target flag is checked before work starts, between files and before every retry. A cancelled operation terminates with `app.operation.cancelled`, a `UserActionRequired` kind, and its registry state becomes cancelled.

### 5.2 Command table

| Command | Preconditions | Flow | Result | Stable errors |
| --- | --- | --- | --- | --- |
| `ConnectAccount` | A factory configured as Google Drive; otherwise `app.config.gdrive_missing` | Runs the provider authorization with an auth host; reads account info; stores the credential blob in `CredStore`; adds or updates the vault record; commits a change record when a vault exists | `AccountConnected` | `app.config.gdrive_missing`, `app.provider.unsupported`, `app.account.exists`, `app.account.not_disconnected`, provider and credential-store errors |
| `DisconnectAccount` | Account exists | Best-effort provider revoke; delete the credential slot; commit status `disconnected`; emit account status; keep all vault records and remote data | `AccountDisconnected` | `app.account.not_found`, `app.vault.locked`, database errors |
| `RemoveAccount` | Account exists | Non-master with parts: plan and journal a migration to the remaining accounts, copy, verify, commit, delete old objects, then remove the account. Master: choose the lowest other active account, copy vault and recovery objects, commit the role swap, mirror, delete the old vault objects, then remove the old account | `AccountRemoved` | `app.account.not_found`, `app.account.master_move_unavailable`, `app.operation.in_progress`, `storage.placement.insufficient_space`, `app.vault.locked` |
| `CreateVault` | No vault exists; at least one connected account | Generate vault and device identifiers, vault key, file key and five recovery keys; seal and upload the envelope, five recovery copies and snapshot revision zero; initialize and rebuild the database; store the key blob; mark the first account master | `VaultCreated` | `app.vault.exists`, `app.account.none_connected`, `app.vault.create_failed`, provider, crypto and database errors |
| `UnlockVault` | Account with the master vault is available | Read the highest envelope revision, open it with the password, store the key blob, download the newest valid snapshot and later change records, rebuild the database and projection | `VaultUnlocked` with `Password` | `app.vault.invalid_password`, `app.vault.not_found`, `app.vault.corrupt`, `app.account.master_missing` |
| `UnlockWithRecoveryKey` | Account with the recovery location is available | Validate the key checksum, derive the lookup identifier, download and open the matching copy, set the new password on a fresh envelope revision, upload a fresh recovery set and journal it at new-copies-uploaded, then rebuild; the consumed set is deleted only on confirmation | `VaultUnlocked` with `RecoveryKey` | `app.recovery.invalid_key`, `app.recovery.copy_missing`, `app.vault.corrupt` |
| `ChangePassword` | Vault unlocked | Open the current envelope with the current password, seal revision plus one with the new password and a fresh salt, upload it and resolve the envelope race | `PasswordChanged` | `app.vault.invalid_password`, `app.envelope.conflict`, crypto errors |
| `RegenerateRecoveryKeys` | Vault unlocked; password matches the current envelope; no replacement is pending | Verify the password, generate five keys, upload five copies, stop at new-copies-uploaded and return the five keys only on the per-request stream; the old set is deleted only on confirmation | `RecoveryKeysRegenerated` | `app.vault.invalid_password`, `app.recovery.set_incomplete`, `app.operation.in_progress` |
| `ConfirmRecoveryKeysSaved` | Vault unlocked; a recovery-set replacement is pending | Delete the previous set by its stored lookup IDs, make the new set current, emit the recovery status and finish the journal | `RecoveryKeysConfirmed` | `app.operation.not_found`, provider and database errors |
| `RotateVaultKey` | Vault unlocked; no pending operation from another device | Journaled rotation through dual-key envelope, new snapshot, old-object deletion, single-key envelope and recovery-set removal; other devices pause through the pending marker | `VaultKeyRotated` | `app.vault.invalid_password`, `sync.rotation.other_device_pending`, `sync.rotation.local_pending` |
| `UploadFiles` | Vault unlocked; parent is a folder; paths exist | For each path: read bytes, detect metadata and thumbnail, create a pending node, run placement and journaled upload, verify parts, commit parts and completed metadata; emit progress | `UploadCompleted` | `app.file.read`, `app.upload.no_capacity`, storage, provider and crypto errors |
| `DownloadFile` | Vault unlocked; file is complete or flagged | Verify provider metadata for every part, stream and verify parts, decrypt, write the destination | `DownloadCompleted` | `app.file.not_found`, `app.file.flagged`, `app.file.write`, storage errors |
| `CreateFolder` | Vault unlocked; parent folder exists; name valid and unique | Build the virtual tree, create one folder node and commit the operation | `FolderCreated` | `vfs.*` errors, `app.vault.locked` |
| `Rename` | Vault unlocked; node exists and is not root | Build the tree, rename, commit the patch | `Renamed` | `vfs.*` errors |
| `Move` | Vault unlocked; node and target folder exist | Build the tree, move, commit the move and modification | `Moved` | `vfs.*` errors |
| `Delete` | Vault unlocked; node exists and is not root | Mark the subtree deleting, delete every part permanently through the storage journal, commit node deletion for the subtree | `Deleted` | `vfs.*` errors, `storage.*`, provider errors |
| `SetEncryptionDefault` | Vault unlocked | Commit a storage-configuration patch; affect new uploads only | `EncryptionDefaultSet` | `app.vault.locked`, database errors |
| `CancelOperation` | Target identifier is known and not terminal | Set the target cancel flag and mark the target cancelled | `OperationCancelled` | `app.operation.not_found`, `app.operation.finished` |

### 5.3 Replay and ordering

- The request identifier is the whole identity. A different payload under the same identifier is a replay, matching the protocol contract.
- The registry is the in-memory replay store. Mutating command identifiers are recorded in SQLite when they finish; after a restart, a replay of one of them is refused with `app.operation.finished` instead of re-executing it.
- A query never carries an identifier and is never cached.

---

## 6. Query dispatch

| Query | Source | Result | Errors |
| --- | --- | --- | --- |
| `ListFolder` | `Database::children_of` | Ordered `FolderListing` | `vfs.node.not_found`, database errors |
| `GetFile` | `Database::node`, parts and thumbnail reference | `FileDetail` with split, protection and integrity indicators | `app.node.not_file`, `app.node.not_found` |
| `Search` | FTS5 name index | `SearchResults` with the original text | database errors, `app.query.limit` when the limit is zero or above 1000 |
| `ListAccounts` | `Database::accounts` | `AccountList` ordered by account identifier | database errors |
| `GetStorageStats` | Account rows and reservations | `StorageStatsReport` | database errors |
| `GetRecoveryStatus` | Cached recovery count; refreshed by listing when unlocked | `RecoveryStatusReport` | none |
| `GetSettings` | Storage configuration and local launch policy | `SettingsSnapshot` | database errors |
| `GetOperations` | Operation registry | `OperationList`, newest last | none |
| `GetSessionState` | In-memory vault identity and session | `SessionStateReport` | none |
| `GetThumbnail` | `Database::thumbnail_ref` and the cache directory through `LocalFiles` | `Thumbnail` with optional JPEG bytes | `app.node.not_found`, `app.node.not_file` |

Queries never perform network access. A query on a locked vault still answers from the persisted projection. `GetRecoveryStatus` reports the last known count, zero before any unlock. Thumbnail bytes cross the bus only as the reply to `GetThumbnail`; a stored reference whose cache file cannot be read yields the absent image and a warn-level log.

---

## 7. Events

- Per-request: `Accepted`, `Progress` (bytes, items or steps), one terminal.
- Global: `VaultUnlocked`, `VaultLocked`, `AccountStatusChanged`, `RecoveryStatusChanged`, `SyncStateChanged`, `FileFlagged`, `OperationProgress`.
- Global events carry identifiers, revisions, counts and states only. They never carry a password, key, recovery key, token, thumbnail bytes or free provider text.
- A global broadcast overflow is the protocol's concern; the app uses an overflow-preserving broadcast with capacity from the builder.

---

## 8. Cloud object interaction

- One checked master account owns the Vault and Recovery locations. Secondary accounts own Data locations only.
- Object names follow the vault crate: `envelope-` plus twenty revision digits, `snapshot-` plus twenty revision digits, `change-` plus twenty revision digits and eight hexadecimal digits, and a recovery lookup identifier of thirty-two hexadecimal digits.
- The app lists by location, not by exact name, whenever a revision must be discovered: envelope selection takes the highest revision and the earliest provider creation time; snapshot selection tries snapshots from highest revision down; change records are grouped by revision and resolved with the sync crate.
- Uploads use `unifs_sync::upload_object` with the configured MIME type and a cancel flag.
- Downloads read the whole object in bounded chunks. Vault objects are small; file parts use the storage engine.
- The app deletes a losing envelope or change record after a race, and deletes old-key vault objects only after a new snapshot has been written and verified.
- Every vault object is authenticated by the crypto or vault crate before it influences state. A decode failure is `Integrity` and never a silent repair.

---

## 9. Account lifecycle

### 9.1 Connect

1. If no factory is configured, fail with `app.config.gdrive_missing`; otherwise reject a factory that does not identify as Google Drive.
2. Build an auth host with the injected browser, a fresh cancel flag and the injected clock.
3. Await authorization. Store the returned credential blob only through `CredStore`.
4. Read account info and quota. A missing quota becomes unknown.
5. Before a vault exists, store credentials under the bootstrap slot and keep the account in memory for vault creation.
6. After a vault exists and is unlocked, add the account record and commit `AccountAdded`. If the account already exists, use the reconnect path.
7. Emit `AccountStatusChanged`.

### 9.2 Reconnect

- `reconnect_account_id` targets an existing disconnected account.
- The authorization flow runs again. The credential slot is replaced, the provider runtime returns, the record's status becomes active and its display identifier and capacities update.
- A connected account cannot be reconnected; the command fails with `app.account.not_disconnected`.

### 9.3 Disconnect

- Revocation is best effort. A failure never blocks local disconnection and is not surfaced as a command failure.
- Credentials are deleted, the provider runtime is dropped, and the account record becomes disconnected.
- No remote object, vault record or part mapping is deleted.

### 9.4 Remove

- Removal with parts plans a migration with the storage engine: whole parts are preferred, split only when no remaining account fits, and insufficient space fails before any copy.
- Migration is journaled, streams each source part once through bounded chunks into the destination segments, hashes the source part and each destination segment incrementally, verifies size and provider checksum, commits `PartsSet`, deletes old objects only after the commit, and removes the account last.
- Master removal copies every envelope, snapshot, change record and recovery copy to the lowest other active account, verifies each copy, commits the role swap, mirrors the new change record, deletes the old vault and recovery objects, and then removes the old account.
- One removal or master move runs at a time; a second request fails with `app.operation.in_progress`.
- A cancellation before the vault commit rolls back only the new copies and releases reservations; after the commit the operation rolls forward.

### 9.5 Bootstrap slots

- Before a vault identifier exists, OAuth credentials use a bootstrap slot derived from a per-process bootstrap vault identifier generated from the injected RNG.
- On successful vault creation, every pending credential is re-keyed to the real vault identifier and the bootstrap entries are deleted.
- On a fresh device, unlock tries the pending accounts, discovers the account whose Vault location contains an envelope, and re-keys that credential after the vault identifier is read from the snapshot container header.

---

## 10. Vault lifecycle

### 10.1 Creation

1. Requires at least one connected account and no existing vault.
2. Generates the vault identifier and device identifier from the injected RNG.
3. Generates Vault Key version one and File Key version one.
4. Seals envelope revision one and uploads `envelope-00000000000000000001`.
5. Generates five recovery keys, seals five recovery copies and uploads them under their lookup names.
6. Builds snapshot revision zero with the root folder, the connected accounts and the new storage configuration; the root node uses the nil UUID so the frozen protocol can address it without an additional query; uploads `snapshot-00000000000000000000`.
7. Initializes the database and rebuilds the projection from the snapshot.
8. Stores the key blob and emits unlock and recovery events.

### 10.2 Unlock and rebuild

1. Selects the master account from the projection, or discovers it from pending accounts.
2. Lists the Vault location, parses envelope names, selects the highest revision with earliest provider creation, downloads it and checks the Argon2id bounds before deriving.
3. A failed open is reported as an invalid password and never as raw crypto text.
4. Stores the key blob.
5. Lists snapshots and takes the highest revision that decodes and authenticates. A corrupt newest snapshot falls back to the next lower valid snapshot and records the fallback in the sync state.
6. Lists change records, selects the winner per revision, verifies and applies contiguous records above the snapshot revision. A gap stops the replay at the last valid revision and sets the sync state to conflict.
7. Rebuilds SQLite, writes thumbnails into the cache, sets the sync state and emits `VaultUnlocked`, `RecoveryStatusChanged` and `SyncStateChanged`.

### 10.3 Password change

- Requires the current password even while the session is unlocked, because the envelope is opened again.
- The keys do not change. Only the envelope revision and the password-derived wrap change.
- A revision race re-reads the winning envelope and retries with the next revision, bounded by three attempts.

### 10.4 Recovery unlock

- The recovery key is validated locally by checksum before any network request.
- The lookup identifier selects exactly one recovery copy. A missing copy is `app.recovery.copy_missing`.
- Before any new envelope is published, the recovered key lists must authenticate the newest readable snapshot. A copy left behind by an older rotation or master move fails `app.recovery.copy_stale` and the envelope and other copies stay untouched.
- A new envelope is written under the mandated new password at revision plus one.
- A fresh set of five recovery copies is generated, uploaded, journaled at new-copies-uploaded with the previous lookup IDs, and returned in the `VaultUnlocked` result. The used copy and the rest of the old set stay valid until `ConfirmRecoveryKeysSaved` deletes them by their stored lookup IDs.
- The database is rebuilt from the cloud after the envelope is replaced.

### 10.5 Recovery-set regeneration

- The command carries the password and returns a fresh set without deleting the old one.
- Five new keys are generated, five copies are uploaded, and the journal stops at new-copies-uploaded with the previous lookup IDs. The five plaintext keys travel only on the per-request `Completed` event.
- `ConfirmRecoveryKeysSaved` deletes the previous set by those stored lookup IDs, makes the new set current, and finishes the journal.
- A crash or partial failure before confirmation rolls back the new copies and leaves the old set usable.

### 10.6 Vault-key rotation

1. Refuse when local uncommitted work exists or another device has a pending operation.
2. Commit a `PendingOpSet` with `VaultKeyRotation` and a `RotationStarted` operation.
3. Generate Vault Key version plus one.
4. Seal and upload a dual-key envelope at revision plus one.
5. Write a snapshot at the current revision under the new key.
6. Delete old-key snapshots, change records and any old backup vault objects.
7. Upload a single-key envelope at revision plus two.
8. Generate five new recovery copies and upload them, emit the recovery status and return the new keys in the `VaultKeyRotated` result. Old copies are pruned only by a later completed replacement, never before the new keys are delivered.
9. After the single-key envelope is published, commit one final change record that clears this rotation's pending operation and records `RotationFinished`; the snapshot no longer drops unrelated pending operations.
11. Every rotation state is persisted in SQLite under the request identifier. `UnifsApp::resume_rotation` reads the pending state, opens the latest envelope (including a dual-key envelope), converges the snapshot and envelopes, regenerates the recovery set and finishes the journal. The new Vault Key is read from the dual-key envelope, never from the journal. Password change and recovery-set replacement persist their journals in the same way.

### 10.7 Compaction and backup

- Backup: the second connected account receives the `Backup` role. After every master commit, compaction and recovery/rotation step, the latest envelope, snapshots, change records and recovery copies are mirrored with the vault mirror plan. A mirror failure never fails the master commit; it sets the local `backup_behind` status for the desktop. An upload is mirrored only after its journal reaches `VaultCommitted`.
- Compaction runs after every master commit (except while a rotation is open). It selects each revision's winner with the sync rule, uses the configured record and age triggers, writes the target snapshot when needed, deletes folded change records and excess snapshots, and is safe when two devices compact the same revision. An upload compaction runs only after its journal reaches `VaultCommitted`.

### 10.8 Launch session restore

1. At core build, when the database records a vault, the credential store holds the key blob, and password-at-launch is off, the core rebuilds the unlocked session from the persisted projection without a password and without network access.
2. The projection supplies the vault identifier, revision, accounts, nodes, parts, storage configuration and pending operations; the key blob supplies the vault key version; the sync row supplies the envelope revision; the recovery lookups supply the cached recovery count.
3. The launch flow broadcasts `VaultUnlocked` and refreshes the cached recovery count. The event may be broadcast before any bus subscriber exists, so consumers read `GetSessionState` at boot instead of inferring the state from events.
4. The applied log restarts at the local revision without remembered winner names. The first poll reconciles with the cloud; a snapshot ahead triggers a rebuild, and a late winner below the local revision is detected only after that rebuild.
5. A missing blob, an unavailable credential store or a failed rebuild leaves the session locked. The failure is logged with its stable code and never repaired silently.

---

## 11. File flows

### 11.1 Upload

1. Resolve the parent folder and validate every path.
2. Open the file through `LocalFiles`, take its size, and read one transport-piece prefix for MIME and media probing. The rest of the file is read through the source adapter as the storage engine asks for plaintext, so the app never holds the whole file.
3. Detect MIME with the media crate, falling back to the extension and then to `application/octet-stream`.
4. Probe media best effort and render an image thumbnail best effort. Unsupported media never blocks an upload.
5. Choose the encryption mode from the command override or the vault default. File Key version one is used.
6. Create a pending file node and commit `NodeCreated`.
7. Refresh each account's quota, build account spaces with reservations and headroom, plan placement and run the journaled streaming upload with the real storage engine. The prefix is replayed and the remaining bytes come from the open file one bounded chunk at a time. The commit sink captures the storage change; the vault commit follows immediately.
8. Derive the per-file key for encrypted files.
9. Persist `VaultCommitInFlight` with the change-record name before uploading `PartsSet`, a completed `NodeUpdated` and `ThumbnailSet` in one change record.
10. A winning record reaches `VaultCommitted`; release reservations through the storage engine, mark the journal complete, then mirror and compact, and emit progress.
11. On failure before the vault commit, delete uploaded parts and commit `NodeDeleted` for the pending node. On an error or crash after the record upload, resolve the outcome by listing the log for the stored record name: a winning record is applied and the upload rolls forward, an absent or losing record deletes the parts and rolls back.
12. Multiple paths run in order. The first failure fails the command; earlier complete files stay committed.

### 11.2 Download

1. Resolve the node and its parts. Folders, pending files and deleting files are rejected.
2. Verify provider metadata for every part before reading data.
3. Stream the parts in order, verify the application hash and decrypt when needed.
4. A mismatch flags the node, emits `FileFlagged`, and fails with an `Integrity` error. Nothing is repaired or deleted.
5. Stream the plaintext into a temporary file beside the destination through `LocalFiles`. A complete read is flushed and renamed over the destination; a failure or flag removes the temporary file and leaves the destination untouched.
6. Partial ranges are supported by the storage engine; the first-release protocol command downloads the whole file because its payload carries no range.

### 11.3 Delete

1. Mark every node in the subtree `deleting` in one change record.
2. For every file, run the storage delete journal: delete each part permanently, treating an already missing object as deleted.
3. Commit `NodeDeleted` for the subtree in child-first order.
4. A provider failure leaves the subtree hidden as deleting and returns the engine error; a later delete resumes.

### 11.4 Folder, rename, move

- List, search and get hide nodes with `pending` or `deleting` status.
- The app builds a `vfs::Tree` from the current projection for every mutation.
- Duplicate names, root protection, cycles and moves into descendants are rejected by the vfs crate and mapped unchanged.
- An operation with no changes still returns its success result.

---

## 12. Synchronization

### 12.1 Local commit

1. Load the vault state and the Vault Key for the current key version.
2. Prepare a change record for revision plus one with the injected clock and RNG.
3. Encode, compress and encrypt it, then upload it with its structural name.
4. List the location and resolve the same-revision race using provider creation time and suffix order.
5. A win validates the record against the pure vault state first, applies the SQLite transaction next, writes thumbnails, and swaps the in-memory state. A retry of an already applied revision converges without a second mutation.
6. A loss deletes the local record, downloads and applies the winner, rebases the local operations, and retries while the rebase is mergeable. A rebase conflict returns `app.sync.rebase_conflict` with `Conflict`.
7. After the upload, re-read the envelope and call the sync commit verification. The observed key version is the newest published snapshot's container header, read as a bounded ranged download: every rotation republishes the snapshot at the new key version, while password changes and recovery unlocks leave it untouched, so a revision-only difference still commits. A key-version difference re-encodes and re-uploads the record under the observed key when the keyring holds it, and otherwise deletes the uploaded record and refuses with `app.sync.stale_key` so the user re-unlocks onto the rotated key. The initial seal fails fast with the same refusal when the keyring has already moved past the session's version. A vault without any published snapshot skips the comparison.
8. Update the sync state and emit `SyncStateChanged`.

### 12.2 Polling

- One background task polls at `sync.poll_interval`. It does nothing while the vault is locked.
- It lists change records, builds revision candidates, and calls the sync planner with the applied log and the rotation observation derived from pending operations.
- `Apply` downloads, decrypts, verifies and applies contiguous winners.
- A late winner triggers a projection rebuild from the last snapshot and the log.
- A rotation started by another device pauses polling and emits `PausedForRotation`. A finished rotation resumes and requests the password once, which the core represents as `SyncStateChanged` plus the need for a later unlock.
- Polling and commits take the same core mutex, so they never interleave a read of the state with a write.

### 12.3 Rebuild

- Rebuild downloads the latest valid snapshot, replays every contiguous winner, calls `Database::rebuild`, restores thumbnails and replaces the in-memory state.
- A failed record authentication stops at the last good revision, keeps the projection at that revision and emits the conflict sync state. The newest corrupt snapshot is skipped in favor of the next lower revision.

---

## 13. Errors

### 13.1 Application error type

One `thiserror` enum. Each variant owns a stable code and maps to one of the nine `unifs_types::ErrorKind` values. Engine variants carry the engine error unchanged and reuse its code and kind.

| Situation | Code | Kind |
| --- | --- | --- |
| No provider factory configured (kept for callers that require one; not a build error) | app.config.provider | UserActionRequired |
| Invalid Google Drive client identity | app.config.gdrive | UserActionRequired |
| Google Drive client identity not configured | app.config.gdrive_missing | UserActionRequired |
| Invalid bus capacity | app.config.bus | UserActionRequired |
| Tokio runtime cannot start | app.runtime.start | Bug |
| Database open or initialization | app.database.open / app.database.* | passes through the database kind |
| Database lock or command-completion persistence unavailable | app.database.unavailable | Bug |
| Vault already exists | app.vault.exists | Conflict |
| Vault not found at the master | app.vault.not_found | NotFound |
| Vault locked | app.vault.locked | UserActionRequired |
| Invalid password | app.vault.invalid_password | UserActionRequired |
| Vault object integrity failure | app.vault.corrupt | Integrity |
| Envelope race lost | app.envelope.conflict | Conflict |
| Recovery key malformed or checksum mismatch | app.recovery.invalid_key | UserActionRequired |
| Recovery copy absent | app.recovery.copy_missing | NotFound |
| Recovery copy predates the current vault key | app.recovery.copy_stale | UserActionRequired |
| Recovery set generation failed | app.recovery.set_incomplete | UserActionRequired |
| No connected account | app.account.none_connected | UserActionRequired |
| Master account missing or not connected | app.account.master_missing | UserActionRequired |
| Account not found | app.account.not_found | NotFound |
| Account already connected | app.account.exists | Conflict |
| Account not disconnected | app.account.not_disconnected | Conflict |
| Master move has no other account | app.account.master_move_unavailable | UserActionRequired |
| A removal or master move is already running | app.operation.in_progress | Conflict |
| Commit attempted while synchronization is paused | app.sync.paused | Conflict |
| Session key behind the published vault key | app.sync.stale_key | UserActionRequired |
| Provider identifier unsupported | app.provider.unsupported | UserActionRequired |
| Local file read or write | app.file.read / app.file.write | Transient |
| File not found or not a file | app.file.not_found / app.node.not_file | NotFound |
| File flagged | app.file.flagged | Integrity |
| Upload without capacity | app.upload.no_capacity | QuotaExceeded |
| Operation not found | app.operation.not_found | NotFound |
| Operation already terminal | app.operation.finished | Conflict |
| Operation cancelled | app.operation.cancelled | UserActionRequired |
| Rebase conflict | app.sync.rebase_conflict | Conflict |
| Search limit outside one through one thousand | app.query.limit | UserActionRequired |
| Engine error | engine code | engine kind |
| Protocol error | protocol code | protocol kind |

### 13.2 Context assembly

- Every `ErrorDto` carries the request identifier.
- Account and node identifiers are attached when the flow knows them.
- The vault identifier is attached when the session is unlocked.
- Provider retry-after is copied from the provider error.
- No free-form text, provider body, URL, token, password or key is ever placed in the context.
- An engine code that fails protocol token validation is replaced by `app.error.code_invalid` with kind `Bug`.

---

## 14. Logging and secret handling

- The app logs structured spans and events with `tracing`.
- Allowed fields: request identifier, command kind, operation state, vault identifier, account identifier, node identifier, revision, byte counts and error code.
- Never logged: password, recovery key, Vault Key, File Key, key blob, credential blob, authorization code, token, plaintext file bytes or raw provider text.
- Secret types owe their redaction to their own crates. The app never prints an engine error's `Debug`; it prints only the stable code.
- The key blob is held in `credstore::SecretBytes` both in the store and in the session fallback, and is zeroized on drop.
- A captured-log integration test runs creation, unlock, password change and recovery flows with fixed secret values and asserts that no value appears in any log line.

---

## 15. Runtime ownership and concurrency

- `UnifsApp` creates one multi-thread tokio runtime with all features enabled.
- The service loop owns the command and query receivers. Every accepted command is registered in the operation registry at submission, then non-cancellation commands run on one ordered worker thread, so commands execute in submission order. `CancelOperation` is handled immediately by the service loop because it only touches the registry.
- File-backed databases open a second SQLite connection for queries. The service loop answers queries from that connection without taking the core mutex, so listing, search and stats do not wait for an upload or rotation. In-memory databases answer from the shared state under the core mutex.
- One `CoreState` mutex serializes vault-state mutation, database access and provider-backed vault operations. This trades throughput for a simple, auditable correctness story in the first headless release.
- The operation registry, the provider map and the credential store are independently shareable so cancellation and replay do not wait on the core mutex.
- The sync task and the command flows take the same core mutex, so a commit never observes a half-applied poll.
- Shutdown aborts the service and sync tasks, drops the endpoints and shuts the runtime down in the background.

---

## 16. External crates

| Crate | Role | Approval |
| --- | --- | --- |
| `tokio` | Runtime, tasks, time, synchronization | technical-spec.md 3.3 |
| `async-channel` | Command, query and per-request endpoints | technical-spec.md 3.3 |
| `async-broadcast` | Global event broadcast | technical-spec.md 3.3 |
| `tracing` | Structured logging | technical-spec.md 3.3 |
| `thiserror` | Application error enum | technical-spec.md 3.3 |
| `uuid` | Identifier construction from injected randomness | technical-spec.md 3.3 |
| `serde` + `ciborium` | Durable storage and key-operation journal payloads | technical-spec.md 3.3 |
| `getrandom` | OS entropy adapter | technical-spec.md 3.3 (`rand`/`getrandom`) |
| `reqwest` | HTTP client passed to the Google Drive factory | technical-spec.md 3.3 |
| `zeroize` | Not a direct dependency; secret values stay in the owning crates | technical-spec.md 3.3 |

`getrandom` and `uuid` are adapter dependencies documented here under the autonomous delivery policy. No new dependency is introduced beyond the approved list.

---

## 17. Test plan

Every test is headless and drives the core through the protocol bus, except pure adapter tests. Ordered micro-features:

| # | Name | Sections | Layer | Key cases |
| --- | --- | --- | --- | --- |
| 1 | builder_and_endpoints | 4.1, 4.2, 15 | integration | Build with mock factory and in-memory database; handle protocol version; command and query endpoints open; drop closes them |
| 2 | account_lifecycle | 5.2, 9, 12.2, 12.3 | integration | Connect through auth host and mock factory; credential stored in the memory store; second account; reconnect; disconnect revokes and keeps records; remove unused account; migrate an in-use secondary; move the master; insufficient space; idempotent rerun |
| 3 | vault_creation | 5.2, 10.1 | integration | Create with one and two accounts; envelope, five recovery copies and snapshot exist; database initialized; recovery status five of five; second create rejected |
| 4 | vault_unlock_and_rebuild | 5.2, 10.2 | integration | Unlock after create; wrong password; delete projection and unlock again; corrupt newest snapshot falls back; corrupt change record stops at the last revision |
| 5 | password_recovery_and_rotation | 5.2, 10.3 through 10.6 | integration | Change password; old password fails; regenerate returns five redacted keys; confirmation deletes the old copies; recovery unlock with a generated key sets the new password; rotation increments key version and envelope revisions; pending rotation blocks a second rotation |
| 6 | file_tree_mutations | 5.2, 6, 11.4 | integration | Create folder, list, rename, move, duplicate name, root protection, delete folder subtree, set encryption default reflected in settings |
| 7 | upload_and_download | 5.2, 11.1, 11.2 | integration | Upload plain and encrypted files; list and get detail; download bytes match; split placement across accounts; wrong destination fails; external modification flags on download; delete removes parts |
| 8 | sync_and_commit | 12 | integration | Local commit increments revision; two-device race resolves to winner; late winner rebuilds; polling applies a remote record; rotation observation pauses; global sync events |
| 9 | idempotency_and_cancellation | 5.3, 5.1 | integration | Replay returns the cached result once; different payload under the same identifier replays; cancel a queued operation; cancel an unknown identifier fails |
| 10 | failure_mapping_and_logs | 13, 14 | integration, security | Armed provider failures map code and kind; error context contains no provider text; captured logs contain no password, key or recovery key |
| 11 | queries_and_operations | 6, 5.1 | integration | Every query after populated state; stats totals; operations list states; search limit validation |
| 12 | durable_journals_and_restart | 10.2, 12, 15 | integration, crash | Storage and key journals persist; an interrupted upload rolls back; an interrupted delete resumes; a pending rotation resumes from SQLite; orphan reservations are swept |
| 13 | recovery_key_delivery | 10.1, 10.4, 10.6 | integration | Create, unlock with a recovery key and rotation return the five new keys only on the per-request result |
| 14 | migration_and_master_move | 9.4, 12.2, 12.3 | integration | Copy, verify, commit and delete a secondary's parts; insufficient space fails before copying; master move copies the vault and recovery set and swaps roles |
| 15 | backup_and_compaction | 10.7 | integration | The second account holds mirror copies; mirror failure sets the behind status without failing the commit; compaction folds the log at the record trigger |
| 16 | video_frame_port | 11.1 | unit | An injected video frame decoder produces a thumbnail; absent decoder keeps metadata and skips the thumbnail |
| 17 | launch_session_restore | 6, 10.8 | integration | `GetSessionState` reports no vault, locked and unlocked; a file-backed relaunch rebuilds the session without a password; password-at-launch keeps the relaunch locked |
| 18 | thumbnail_query | 6 | integration | A file without a thumbnail returns the absent image; an uploaded image returns the cached JPEG bytes; a folder and an unknown node are rejected with their stable codes |

Coverage: 85.89% line coverage measured with `cargo llvm-cov -p unifs-app --all-targets`, with full line coverage on the error mapping, operation registry and secret-log gate.

---

## 18. Fixtures

| Asset | Location | Purpose |
| --- | --- | --- |
| none binary | — | The app owns no binary format. All vault and container bytes are produced by their owning crates. |
| fixed seeds and timestamps | test source | Deterministic clock and RNG inputs for every integration test. |
| test passwords and recovery keys | test source | Fixed non-production values used only to prove redaction. |

---

## 19. Done criteria

- Every command and query in `unifs-protocol` is dispatched by this crate; none returns an unimplemented placeholder.
- Every flow in sections 5, 6 and 9 through 12 is implemented and covered by headless tests.
- `specs/unifs-app.md` exists before the first line of crate code and was committed first.
- `cargo fmt --all`, `cargo clippy -p unifs-app --all-targets -- -D warnings`, `cargo nextest run -p unifs-app --all-targets`, `bash scripts/check-dependency-rules.sh`, `cargo deny check` and a workspace clippy pass.
- No comments, rustdoc or spec citations in code, fixtures or scripts; no `unsafe`; no `unwrap`, `expect` or `panic` outside tests.
- No secret reaches a global event, an error context, a log line or SQLite.
- OAuth credentials and key blobs cross `CredStore` only.
- No tokio type appears in any engine public API because of this crate.
- The crate depends only on approved external crates and workspace crates.

---

## 20. Decision log

| Topic | Decision | Source |
| --- | --- | --- |
| Crate role | Composition root and bus server only; no engine policy duplicated | technical-spec.md 3.1 |
| Runtime | One tokio multi-thread runtime owned by the app | technical-spec.md 4.6 |
| Bus service | One service loop, one task per command and query | technical-spec.md 5, 15 |
| Concurrency | One ordered command worker; queries use a second SQLite connection for file-backed databases; one core mutex still guards vault state across the sync task | refined here for a simple, auditable first headless release |
| Replay | In-memory watch-channel registry keyed by request identifier; bounded history | technical-spec.md 5.2 |
| Cancellation | Cooperative flag checked before work, between files and before retries; storage's internal per-piece flag is not injectable | storage public API; refined here |
| Credentials | Stored only through `CredStore`; bootstrap slot before a vault identifier exists | technical-spec.md 7.7; refined here |
| Keys | CBOR key blob in `CredStore`; session fallback only when the store is unavailable | technical-spec.md 7.7 |
| Vault creation | Upload envelope, five recovery copies and snapshot revision zero before database initialization | technical-spec.md 8.1, 10.2 |
| Initial account role | The first connected account becomes master; the second becomes backup; the rest become secondary | refined here |
| Commit verification | Observed key version read from the newest snapshot container header through a bounded ranged download; a stale session refuses with app.sync.stale_key and deletes its upload; the rotation marker window between the dual and single envelope publishes is usually shorter than a poll interval, so this refusal is the practical stale-device backstop | specs/unifs-sync.md 4.2; section 12.1 |
| Post-commit maintenance | Mirror failures stay best-effort behind the documented backup_behind status; compaction failures log a warning with their stable code and kind | section 12.1 |
| Vault object limits | The decode and object limits come from `vault.decode_limit_bytes` and `vault.object_limit_bytes`; the encode path refuses an object above the decode limit before upload | section 8; technical-spec.md 4.1 |
| Folder key version | A new folder records the current vault key version | refined here |
| Default credential store | The operating-system keyring is the default on supported platforms; tests inject the memory store and `credstore_available` reflects the probe | technical-spec.md 7.7 |
| Root node identity | The root folder uses the nil UUID so the frozen protocol can address it without a new query | protocol 5.5; refined here |
| Unlock | Always re-reads the envelope and rebuilds from the newest valid snapshot plus records | technical-spec.md 12.4 |
| Launch session restore | At build the core rebuilds the session from the persisted projection and stored key blob when password-at-launch is off; no password and no network; failures leave the vault locked | blueprint.md 4.3; refined here |
| Launch applied log | The applied log restarts at the local revision without remembered winners; the first poll reconciles, and a late winner below that revision is detected after a rebuild | refined here |
| Session state query | `GetSessionState` answers from local state regardless of lock, because the launch unlock event may precede subscribers | protocol 5.5; refined here |
| Thumbnail query | `GetThumbnail` reads the cache file through `LocalFiles`; bytes never appear on `NodeSummary` or events; a missing cache file yields the absent image | protocol 9; refined here |
| Snapshot fallback | Corrupt newest snapshot falls back to the next lower valid snapshot | blueprint.md 13.4 |
| Corrupt change record | Stop at the last valid revision and report conflict; never repair silently | blueprint.md 13.4 |
| Password change | Requires the current password even when unlocked; keys unchanged | blueprint.md 4.4 |
| Recovery key delivery | `VaultCreated`, `VaultUnlocked` and `VaultKeyRotated` carry an optional recovery key set; secrets stay on the per-request stream | protocol 5.4; refined here |
| Recovery unlock set | The consumed set is replaced by a fresh five-key set returned with the unlock result | blueprint 4.6; refined here |
| Rotation set | The rotation replaces the recovery set and returns the new keys with the result | blueprint 4.8; refined here |
| Rotation crash recovery | Journal states are persisted in SQLite; `resume_rotation` converges a pending dual- or single-key envelope and finishes the recovery set | technical-spec.md 7.8; blueprint 4.8 |
| Backup location | The second connected account is the backup; every master commit mirrors vault and recovery objects and sets `backup_behind` on failure | technical-spec.md 8.6 |
| Compaction | Runs after every master commit on the configured record and age triggers, chooses winners with `unifs_sync::select_revision_winner`, and never runs while a rotation is open | technical-spec.md 8.4 |
| Storage commit ordering | The engine leaves upload at `PartsVerified` and delete at `NodeRemoved`; the app commits the vault record and then finishes the journal | technical-spec.md 10.2, 10.6 |
| Rotation close | A final change record clears the rotation op and records `RotationFinished`; snapshots preserve unrelated pending operations | technical-spec.md 11.4 |
| Stale recovery copy | Verification against the newest authenticating snapshot runs before publishing; code `app.recovery.copy_stale` | blueprint 4.6, 13.2 |
| Envelope verification | After every change-record upload the app re-reads the envelope and re-encodes under the current key when the key version changed | technical-spec.md 11.1 |
| Object identity cleanup | Rotation deletes old snapshots and change records by provider object id, so duplicate names cannot preserve old-key copies | technical-spec.md 4.8, 8.1 |
| Recovery replacement resume | Generated, uploaded and confirmed states are persisted; unconfirmed new copies roll back from the lookup IDs, and a confirmed replacement is completed | technical-spec.md 7.8 |
| Recovery copy pruning | Old copies are pruned by a later completed replacement after the new keys were delivered; stale copies are refused before any envelope change | blueprint 4.7; refined here |
| Envelope candidate walk | Unlock tries envelope candidates from highest revision down and accepts the highest authenticating one, tolerating decoy duplicates | technical-spec.md 12.4 |
| Recovery duplicate copies | Every object matching a recovery lookup is tried; a decoy does not mask the usable copy | technical-spec.md 7.4 |
| Master move verification | Every copied vault and recovery object is compared by size and provider checksum before source deletion | technical-spec.md 12.3 |
| Bounded reads | Vault object downloads stop at the vault cap and migration ranges stop at the declared segment length | technical-spec.md 4.1, 14 |
| Terminal upload journal | A completed upload journal row is removed after the vault commit so resumable bearer tokens do not persist | technical-spec.md 7.7, 10.2 |
| Node names | Separators, NUL and control characters are rejected in addition to `.`/`..` and NFC checks | blueprint 7.2 |
| Secret rendering | Crypto secret byte debug output is exactly `[redacted]` | technical-spec.md 4.4 |
| Node visibility | Pending and deleting nodes are hidden from list, search and get | blueprint 17.3 |
| Master accounts | Insert and update triggers enforce at most one master; rebuild restores the rotation marker from pending operations | technical-spec.md 9.1, 11.4 |
| Account removal | Parts are migrated with a journaled copy/verify/commit/delete plan; master removal copies the complete vault and recovery set and swaps roles | technical-spec.md 12.2, 12.3 |
| Media thumbnails | Image thumbnails rendered; video frames render through the injected `VideoFrameDecoder`; when no decoder is supplied the video metadata is still stored and the thumbnail is absent | media public API; injected adapter |
| Storage and key-operation journals | SQLite adapters for the storage upload/delete/relocation journal, its reservations and the crypto password/rotation/recovery journals; orphan reservations are swept at startup | storage and crypto public APIs; database schema |
| Download journal | Not persisted; a download is restartable from the projection and has no resumable provider session | storage public API; scope decision |
| Migration and master move | Journaled copy, verify, commit and delete with deterministic destination object names for rollback | technical-spec 12.2, 12.3 |
| Backup role | The second connected account becomes `Backup` automatically; no separate backup-selection command exists in the frozen protocol | protocol 5.1; refined here |
| Streaming | Upload reads plaintext from a source in bounded chunks and download writes authenticated plaintext to a sink, so neither side holds a whole file. The prefix read is one transport piece. Memory is bounded by one piece and one container segment | storage and crypto public APIs; technical-spec.md 7.5, 10.2, 10.3 |
| Sync loop | One polling task; commit and poll share the core mutex | technical-spec.md 11.4 |
| Late winner | Rebuild the projection from the last snapshot and log | technical-spec.md 11.4 |
| Range downloads | The storage engine accepts ranges; the protocol command has no range field and therefore requests the whole file | protocol 5.3 |
| Error mapping | Engine code and kind pass through; app-namespaced codes for composition failures | technical-spec.md 4.3 |
| Error context | Typed identifiers, retry-after and request identifier only | protocol 5.10 |
| Logging | Structured spans; only identifiers, states, revisions and counts | technical-spec.md 4.4 |
| Test style | Headless bus integration with mock provider, memory database for normal flows, file database for restart tests, memory credential store, fixed clock and seed | technical-spec.md 14, 17 phase 7 |
| External adapters | `getrandom`, `uuid`, `reqwest`, `serde` and `ciborium` documented as approved dependencies | technical-spec.md 3.3; autonomous delivery policy |

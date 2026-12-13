# app

## Purpose

`app` is the core runtime of Unifs. It builds the tokio runtime, the bus endpoints, `CoreState` and the background sync task, and it implements every command and query behind the bus. It does not implement crypto, container, placement or vault-format algorithms itself: those live in the engine crates it calls. It is not a UI, not a provider adapter, and not a composition root; `desktop` and `ui-cli` start it, and neither `ui-gpui` nor `ui-cli` links it.

## Position in the workspace

- Depends on every engine crate ([`types`](types.md), [`support`](support.md), [`protocol`](protocol.md), [`provider-api`](provider-api.md), [`oauth-kit`](oauth-kit.md), [`credstore`](credstore.md), [`crypto`](crypto.md), [`vault`](vault.md), [`db`](db.md), [`media`](media.md), [`storage`](storage.md), [`sync`](sync.md), [`vfs`](vfs.md)) and on both provider implementations ([`provider-gdrive`](provider-gdrive.md) as production wiring, [`provider-local`](provider-local.md) used only by integration tests).
- External dependencies are `tokio` (multi-thread runtime, sync, time), `async-channel` and `async-broadcast` for the bus, `reqwest` with rustls for the GDrive factory, `ciborium` for journal payloads, `serde`, `toml`, `thiserror`, `tracing`, `uuid` and `getrandom`.
- The only workspace libraries that depend on `app` are [`desktop`](desktop.md) (the GUI binary) and [`ui-cli`](ui-cli.md) (the CLI binary). [`ui-gpui`](ui-gpui.md) receives a `protocol::CoreHandle` value but declares no dependency on `app`.
- It exists because the dependency rules stop every engine crate from depending on a provider implementation, and stop the UI from depending on the core. `app` is the one place where engines, adapters, providers and ports meet. `scripts/check-dependency-rules.sh` lists `app` outside the `ENGINE` set for exactly this reason.

<!-- dependency-graph -->

## Dependency graph

Direct workspace dependencies and dependents, read from the Cargo manifests.

```mermaid
flowchart LR
    DEPS["workspace dependencies: credstore, crypto, db, media, oauth-kit, protocol, provider-api, provider-gdrive, provider-local, storage, support, sync, types, vault, vfs"] --> app
    app --> USERS["workspace dependents: desktop"]

```

## Main types and traits

| Name | Rustdoc link | Role |
| --- | --- | --- |
| `UnifsApp` | [struct.UnifsApp.html](../api/app/struct.UnifsApp.html) | Built application: owns the tokio runtime, the command/query service task, the sync task, the `CoreState` lock and the shutdown signal. |
| `UnifsAppBuilder` | [struct.UnifsAppBuilder.html](../api/app/struct.UnifsAppBuilder.html) | Collects config, ports, database, provider factory and bus capacities, then builds `UnifsApp`. |
| `AppError` | [enum.AppError.html](../api/app/enum.AppError.html) | One error type over every engine, with a stable code, an `ErrorKind` and an optional retry delay. |
| `LocalFiles` | [trait.LocalFiles.html](../api/app/trait.LocalFiles.html) | Injected filesystem: read, write, ensure directory, streaming read/write, size, rename, remove. |
| `ReadHandle` | [trait.ReadHandle.html](../api/app/trait.ReadHandle.html) | Streaming read handle returned by `LocalFiles::open_read`. |
| `WriteHandle` | [trait.WriteHandle.html](../api/app/trait.WriteHandle.html) | Streaming write handle; `finish` commits the stream. |
| `Browser` | [trait.Browser.html](../api/app/trait.Browser.html) | Opens the OAuth authorization URL in a browser. |
| `VideoFrameDecoder` | [trait.VideoFrameDecoder.html](../api/app/trait.VideoFrameDecoder.html) | Optional source of a decoded frame for video thumbnails. |
| `DecodedVideoFrame` | [struct.DecodedVideoFrame.html](../api/app/struct.DecodedVideoFrame.html) | Raw RGB frame returned by a decoder. |
| `AppRng` | [struct.AppRng.html](../api/app/struct.AppRng.html) | Shared, mutex-protected RNG wrapper that implements `support::Rng`. |
| `SystemClock`, `SystemFiles`, `SystemBrowser`, `SystemRng` | [struct.SystemClock.html](../api/app/struct.SystemClock.html), [struct.SystemFiles.html](../api/app/struct.SystemFiles.html), [struct.SystemBrowser.html](../api/app/struct.SystemBrowser.html), [struct.SystemRng.html](../api/app/struct.SystemRng.html) | Production port implementations used when the builder is not given one. |
| `LoadedConfig` | [struct.LoadedConfig.html](../api/app/struct.LoadedConfig.html) | Result of parsing `config.toml`: `AppConfig`, optional GDrive credentials, local authorize delay and warnings. |
| `ConfigWarning` | [struct.ConfigWarning.html](../api/app/struct.ConfigWarning.html) | One rejected key or unreadable file, with path and stable code. |
| `config_path`, `load_config`, `load_config_from` | [fn.config_path.html](../api/app/fn.config_path.html), [fn.load_config.html](../api/app/fn.load_config.html), [fn.load_config_from.html](../api/app/fn.load_config_from.html) | Locate, read and validate the configuration file. |
| `RecoveryReport` | [struct.RecoveryReport.html](../api/app/struct.RecoveryReport.html) | Counts of repairs performed by `UnifsApp::recover_interrupted`. |
| `encode_storage_journal`, `encode_key_journal_payload` | [fn.encode_storage_journal.html](../api/app/fn.encode_storage_journal.html), [fn.encode_key_journal_payload.html](../api/app/fn.encode_key_journal_payload.html) | Encode journal payloads; used by tests to inject or corrupt journal entries. |
| `sleep_ms` | [fn.sleep_ms.html](../api/app/fn.sleep_ms.html) | Tokio sleep helper exported for composition roots; `desktop` uses it for the local provider authorize delay. |

`CoreState`, `OperationRegistry`, `VaultStore`, `QueryContext`, `RebindSession` and every flow module are crate-private. Their behavior reaches the UI only through commands, queries and `GlobalEvent` values.

## How it works

### Building the runtime

`crates/app/src/builder/mod.rs::UnifsAppBuilder::build` performs the wiring in one pass:

1. Validate the three bus capacities; zero returns `app.config.bus`.
2. Resolve the provider factory: an injected factory wins; otherwise a `GDriveConfig` is turned into a `GDriveFactory` with a rustls `reqwest` client; empty client id or secret returns `app.config.gdrive`.
3. Fill defaults for clock, credential store, RNG, files and browser. Outside Linux, macOS and Windows the default credential store is in-memory.
4. Open the database at the configured path, or in memory. `with_local_database` selects the local-profile flavor.
5. Build the tokio multi-thread runtime.
6. Create a bounded command channel, a bounded query channel and a `GlobalEvent` broadcast with overflow enabled.
7. Open a second `Database` handle for the query context when a database path exists, and register the operation registry with persistence.
8. Build `CoreState`, which restores accounts, pending accounts, deferred accounts, device id and, unless `password_at_launch` is set, an already unlocked session from the stored key blob.
9. Spawn `dispatch::serve` and `sync_task::run`, wrap the command sender, query sender and event receiver in `CoreHandle`, and return `UnifsApp`.

`UnifsApp` owns all of it. `handle()` clones the `CoreHandle`; `shutdown()` signals the watch channel, aborts the two tasks and shuts the runtime down in the background; `Drop` calls `shutdown()`.

### Serving the bus

The dispatch task routes commands, queries and shutdown signals to their owners.

```mermaid
graph LR
    UI[ui-gpui] -- submit --> CC[(command channel)]
    UI -- query --> QC[(query channel)]
    CC --> S[dispatch::serve]
    S -- new command --> W[worker thread]
    W --> CS[CoreState]
    S -- query --> Q{QueryContext?}
    Q -- yes --> DB[(second Database handle)]
    Q -- no --> CS
    CS -- GlobalEvent --> EV[(broadcast)]
    EV --> UI
```

`crates/app/src/dispatch.rs::serve` selects over commands, queries and shutdown:

- A command is first passed through `OperationRegistry::register`. A known request id, or a mutating request id already recorded as completed in the database, becomes a replay: the caller receives `Accepted` followed by the cached terminal event. A new registration returns a `CancelFlag` and is forwarded to a single worker thread. `CancelOperation` is executed inline so it can cancel queued work.
- The worker thread runs `run_command` for one command at a time: send `Accepted`, check cancellation, mark the operation running, emit a sync-state event for mutations, execute the command while holding the `CoreState` lock, finish the registry entry, emit the sync-state event again, refresh the query context, send the terminal event.
- A query is handled on a blocking thread. With a `QueryContext` it reads the second database handle and touches no core lock. Without one, it locks `CoreState`.
- Shutdown ends the select loop and the worker loop.

Commands are serialized on purpose: one mutation at a time, one state.

### Executing a command

`crates/app/src/commands.rs::execute` is a flat match from `protocol::Command` to a flow module; registration decides replay or execution, a single worker runs each new command flow, and each path ends in a terminal `RequestEvent`.

```mermaid
flowchart LR
    R["OperationRegistry::register"] -->|New| X{"Command::CancelOperation"}
    R -->|Replay| P["replay_command"]
    X -->|"yes"| K["run_cancel"]
    X -->|"no"| W["run_command"]
    W --> E["commands::execute"]
    E --> F["vault_flow / files / accounts"]
    F -->|"mutations"| C["commit_ops"]
    F -->|"transfers"| S["storage::upload_stream / download_to"]
    C -->|"returns"| W
    S -->|"returns"| W
    W -->|"OperationRegistry::finish"| T["RequestEvent::Completed / Failed"]
    P --> T
    K --> T
```

| Command | Flow |
| --- | --- |
| `ConnectAccount` | `accounts::connect` |
| `DisconnectAccount`, `RemoveAccount` | `accounts::disconnect`, `accounts::remove` |
| `CreateVault`, `UnlockVault`, `UnlockWithRecoveryKey` | `vault_flow::create`, `unlock`, `unlock_with_recovery` |
| `ChangePassword`, `RegenerateRecoveryKeys`, `ConfirmRecoveryKeysSaved`, `AcknowledgeRecoveryKeys` | `vault_recovery` via `vault_flow` |
| `RotateVaultKey` | `vault_flow::rotate` → `vault_rotation::rotate_inner` |
| `UploadFiles`, `DownloadFile` | `files::upload_files`, `files::download_file` |
| `CreateFolder`, `Rename`, `Move`, `Delete`, `SetEncryptionDefault` | `files::mutations` |
| `CancelOperation` | operation registry |

Each handler re-checks the session or vault state it needs, so there is no separate pre-dispatch guard table.

### Committing to the vault

Every local change becomes a change record through `crates/app/src/commit.rs::commit_ops`:

1. Refuse when `sync_paused` is set (`app.sync.paused`) or the operation list is empty.
2. Load the Key Envelope keys and the Master Vault store.
3. Apply any contiguous newer change records, rebasing the pending operations against each one. A non-mergeable plan returns `app.sync.rebase_conflict`.
4. Prepare the change record at the current vault revision under the current Vault Key version, encode it, and check it against `vault.decode_limit_bytes`.
5. For uploads, mark the upload journal `VaultCommitInFlight` with the record name before the upload, so recovery can resolve the commit.
6. Upload the record.
7. Verify the published key version against the newest envelope and snapshot. If another device rotated the vault first, delete the stale object and re-encode under the newer key; if that key is not in the keyring, return `app.sync.stale_key`.
8. Resolve the revision race. On a win, apply the record locally. On a loss, delete the losing object, apply the winner, rebase and retry. No progress plus a lost race returns `app.sync.rebase_conflict`.
9. `after_commit` mirrors the vault to the Backup account and runs compaction. A mirror failure inside `mirror_location` sets `backup_behind`; failures before that step and the final mirror result are discarded silently. A compaction failure is logged. Neither fails the commit.

`apply_record` applies the decoded record to the in-memory `VaultState` and to the database projection, writes returned thumbnails into the cache directory, and updates the applied log separately.

### Vault lifecycle flows

**Create.** `crates/app/src/vault_flow.rs::create` requires no session and no persisted vault, and at least one pending or connected account. The first pending account in `pending_order` becomes Master, the next becomes Backup, the rest Secondary. A `RebindSession` moves bootstrap credentials to vault-scoped slots. `prepare_fresh_vault` then runs these steps:

1. Generate a Vault Key and a File Key at version 1.
2. Seal the Key Envelope at revision 1.
3. Generate five recovery keys and their copies.
4. Build the root `Unifs` folder and a snapshot at revision 0.
5. Mark the recovery set unacknowledged.
6. Upload the envelope, recovery copies and snapshot.
7. Initialize the local database. Any failure deletes the uploaded objects and rolls the rebind back. `publish_created` installs the session and applied log, finishes the rebind, mirrors to Backup and emits `VaultUnlocked`, `RecoveryStatusChanged` and `SyncStateChanged`.

**Unlock.** `discover_envelope` lists Key Envelopes on the Master account when a vault id is known, otherwise on every pending and connected account sorted by id. Envelopes are tried newest revision first. A wrong password on an existing envelope returns `app.vault.invalid_password`; no envelope returns `app.vault.not_found`.

**Rebuild.** `crates/app/src/vault_rebuild.rs` finds the newest snapshot that decrypts with the keyring, starts a `RebindSession` restricted to the accounts in that snapshot, and replays change records from `snapshot.revision + 1` until a gap or an undecodable record. A gap sets `truncated`, and the unlock still succeeds but emits `SyncState::Conflict`. `db.rebuild_with_sync_state` writes the projection; returned thumbnails are written to the cache.

**Unlock with a recovery key.** `prepare_recovery_unlock` parses the key, derives its lookup, finds a matching recovery copy on a candidate account and opens it. It verifies that the recovered keys still open a current snapshot (`app.recovery.copy_stale`), then publishes a new envelope under the new password with the same keys. It generates and uploads a new recovery set and journals every step. The unlock flow then rebuilds from cloud, deletes older envelopes, and reports five copies present.

**Password change.** `vault_recovery::change_password` opens the current envelope to verify the password, journals `started`, then tries up to three times: re-read the newest envelope, seal the same keys under the new password at the next revision, publish it, and treat an `app.envelope.conflict` as a retry. On success it deletes older envelopes, updates the session envelope revision, saves the keyring, updates sync state and finishes the journal.

**Recovery set regeneration.** `regenerate_recovery` refuses while another `RecoverySetReplacement` journal is pending. It generates five new keys, journals the new and previous lookups, uploads the new copies, and stops at `new_copies_uploaded`. The user must confirm with the new keys; `confirm_recovery_keys` checks that every new copy exists, deletes the previous copies, replaces the lookup list, marks the journal done, and marks the recovery set acknowledged. `rollback_recovery_replacement` on `UnifsApp` deletes the new copies and marks the journal failed.

**Vault Key rotation.** `crates/app/src/vault_rotation.rs::rotate_inner` is a resumable state machine keyed by the journal state string:

| Journal state | Step |
| --- | --- |
| `started` | 1 |
| `dual_key_envelope_uploaded` | 2 |
| `new_snapshot_written` | 3 |
| `old_key_objects_removed` | 4 |
| `single_key_envelope_uploaded` | 5 |
| `rotation_finished` | 6 |
| `recovery_set_replaced` | 7 |

1. Mark the recovery set unacknowledged before the first prune or upload.
2. Open the current envelope with the password; a wrong password stops before any change.
3. At step 0, pass `sync::rotation_guard`, commit `PendingOpSet` and `RotationStarted`, and journal `started`.
4. Up to step 1, generate the next key version and publish a dual-key envelope at the next revision, then save both keys.
5. Up to step 3, write a snapshot under the new key, apply newer change records, and rewrite the snapshot until no newer record remains, at most eight rounds. Non-contiguous revisions return `app.sync.paused`. Then delete other snapshots and every record at or below the new revision.
6. Up to step 4, publish a single-key envelope at the next revision.
7. Up to step 5, commit `PendingOpCleared` and `RotationFinished`.
8. Delete every other envelope, replace the recovery set, journal `done`, save the single keyring, mirror, and emit events.

Resumption uses `UnifsApp::resume_rotation`, which reads the pending `VaultKeyRotation` journal and unlocks first when the session is gone.

**Master move.** `crates/app/src/master_move.rs::remove_master` refuses unless the account is Master and another active account exists. It journals `started:<target>`, copies every vault and recovery object to the target (skipping an existing object of the same size, verifying size and, when the provider returns one, the MD5), commits the role swap, copies again, deletes the old Master's objects, removes the account, and journals `done`.

**Secondary removal.** `crates/app/src/migration/mod.rs::remove_secondary` refuses while another migration journal is pending. It plans a placement across the remaining accounts, reserves space, streams each part from the source account while verifying metadata, length and app hash, splits it into segments on destination accounts, commits the new `PartsSet` per file, deletes the old objects, releases reservations and finishes the relocation journal. On a failure inside the copy step it deletes copied segments, releases reservations and applies `Rollback`. A `PartsSet` commit failure returns before that rollback, leaving copied parts, the journal and reservations in place.

### Accounts

`accounts::connect` authorizes through the provider factory using a `ConnectHost` that bridges the injected browser, the command's `CancelFlag` and the clock. It checks cancellation after authorization and after reading account info, rejects a duplicate display identifier (`app.account.exists`), stores the OAuth credential in the vault-scoped slot when a vault exists or in the bootstrap slot otherwise, and then either commits `AccountAdded` or registers a pending account.

`accounts::reconnect` is allowed when the account is `Disconnected`, when its provider cannot be restored, or when the vault is locked and the account is active. It stores the new credential, deletes a stale bootstrap credential, and commits `AccountUpdated` or `AccountAdded`. Any failure restores the previous credential, runtime provider, locations, pending entry and deferred entry.

`accounts::remove` routes to bootstrap removal before a vault exists, to `master_move` for the Master, to `migration` when the account holds parts, and to `finish_removal` otherwise. `finish_removal` deletes both credential slots first, commits `AccountRemoved`, and restores the credentials if the commit fails.

### Uploads and downloads

Upload (`crates/app/src/files/upload.rs`) validates the parent folder and encryption mode. For each path it then:

1. Reads a prefix of `transport.piece_size` bytes and detects the MIME type and media metadata.
2. Renders an image thumbnail, or asks the video decoder for a frame.
3. Creates a `Pending` node and commits it.
4. Derives the per-file key from the File Key when the mode is `Encrypted`.
5. Runs `storage::upload_stream` with adapters for the journal, reservations, hashing, the container transform, progress and retry.

On success it commits `PartsSet`, `NodeUpdated(Complete)` and an optional `ThumbnailSet` through `commit_ops_for_upload`, resolves the commit if that fails, and finishes the upload journal. A storage or provider failure rolls back the upload and deletes the `Pending` node; a commit failure leaves the node in place and returns the mapped error.

Download (`crates/app/src/files/download.rs`) rejects folders and `Pending` or `Deleting` nodes, loads the part list and derives the per-file key from the File Key, writes to `<destination>.unifs-part` through `storage::download_to`, and renames the file only after the sink finishes. A flagged part records the reason, removes the temp file, marks the node `Flagged`, commits that change and returns `app.file.flagged`.

Progress reaches the UI through `BusProgress`: it updates the operation registry, coalesces events at `bus.progress_max_rate`, sends `RequestEvent::Progress` and broadcasts `GlobalEvent::OperationProgress`. Flags are broadcast as `GlobalEvent::FileFlagged`.

### Sync polling

`crates/app/src/sync_task.rs::run` sleeps for `sync.poll_interval` (at least 50 ms), then locks `CoreState` on a blocking thread and calls `sync_flow::poll_once` only when a session exists.

`poll_once` loads the Master Vault store, lists change records and snapshots, builds a `PollState` and `PollInput` (applied log, rotation observation, current time, poll interval, newest snapshot revision) and runs `sync::plan_poll`. Actions:

- `PauseForRotation` / `ResumeAfterRotation` set `sync_paused` and emit the matching sync state.
- `Apply` decrypts one record with the key version from its container header, applies it, records it in the applied log, updates sync state, and emits `Idle`.
- `Rebuild` calls `rebuild_from_cloud`; a compaction gap emits `Conflict`.

A failed poll is logged with its code and kind; the loop continues.

### Interrupted-operation recovery

`crates/app/src/recovery/mod.rs::recover_interrupted` requires an unlocked session. It releases orphaned reservations, then walks journal entries:

- An applied upload journal at `VaultCommitted` or `Complete` is rolled forward: the node is completed from the journal parts.
- A pending upload in `VaultCommitInFlight` is resolved against the cloud. If its record exists and won, the record is applied and the upload finished; otherwise the upload is rolled back.
- Other pending uploads are rolled back: unreferenced provider objects are deleted, reservations released, the journal marked applied, and a still-`Pending` node deleted.
- A pending delete is resumed through `storage::resume_delete` and the node removed.
- A pending relocation is recovered: if no segment is referenced by the projection, its uploaded segments are deleted, then reservations are released and the journal closed.
- An undecodable pending entry releases its transaction and is marked failed; an undecodable applied entry fails the whole call.

Recovery is a public entry point on `UnifsApp`; nothing invokes it automatically on startup.

### Queries

`crates/app/src/queries/mod.rs::execute` serves `ListFolder`, `GetFile`, `Search`, `ListAccounts`, `GetStorageStats`, `GetRecoveryStatus`, `GetSettings`, `GetOperations`, `GetSessionState` and `GetThumbnail`. Queries hide `Deleting` and `Pending` nodes, cap search at 1 to 1000 results, and read thumbnails from the cache directory through `LocalFiles`; a missing cache entry yields `None`.

## Key design decisions

- **One worker thread for commands.** Mutations are serialized, so flows never need cross-command locking inside the vault state. The cost is that one slow upload blocks every other command.
- **The registry is the idempotency layer.** Request ids are the unit of retry: a repeated id gets the cached terminal event instead of running twice, and mutating ids are recorded in the database so a restart still refuses them.
- **Queries can bypass the core lock.** When a database path exists, queries read a second SQLite connection through `QueryContext`. This keeps navigation responsive during long transfers.
- **State is derived, then persisted, then swapped.** `apply_record` computes the next `VaultState`, writes the database projection, and only then replaces the session state; a database failure leaves the session unchanged.
- **Every key change is journaled before it is visible.** Password change, recovery replacement, rotation and Master move write state strings into the journal table and resume from them. The journal is the source of truth for resume, not a step counter in memory.
- **The bootstrap vault id is a temporary credential namespace.** Accounts connected before a vault exists store credentials under a bootstrap id; creation migrates them to the real vault id and clears the bootstrap metadata once no credential remains.
- **Rebinds are a session with rollback.** `RebindSession` separates preparation, credential commit, finalization and rollback so create and rebuild share one credential migration path.
- **Commit verification is optimistic.** A change record can be published before a concurrent rotation is noticed; the head check re-encodes it under the current Vault Key or reports `app.sync.stale_key` instead of publishing unreadable data.
- **The Backup account is a mirror, not a second write path.** Every commit copies vault and recovery objects to the Backup account; a mirror failure sets `backup_behind` but never fails the commit.
- **Compaction never runs during a rotation.** `maybe_compact` returns early while the session reports an open rotation, because deleting records then would break the rotation's convergence loop.
- **Recovery-key one-time use is enforced by deletion, not cryptography.** New copies are uploaded first and previous copies are deleted only after the user confirms the new set; `rollback_recovery_replacement` can undo an unconfirmed set.
- **Ports are injected, decisions are pure.** Time, randomness, files, browser and video decoding enter through traits; planning and policy live in `storage`, `sync`, `vault`, `vfs` and `media`.
- **Secrets never leave the core through events.** Commands return recovery keys once in `CommandResult`; global events carry ids, states and counts only.

## Errors

`AppError` wraps one error per engine with `#[from]`, so `?` works across crate boundaries. `code()` and `kind()` delegate to the wrapped error or return a fixed `app.*` code. Errors remain private values: `Debug` prints only the code.

| Family | Codes | Cause |
| --- | --- | --- |
| Wrapped engines | codes from `db`, `vault`, `crypto`, `storage`, `sync`, `vfs`, `media`, `provider-api`, `credstore`, `support`, `types`, `protocol` | Propagated unchanged through `AppError`. |
| Configuration and runtime | `app.config.provider`, `app.config.gdrive`, `app.config.gdrive_missing`, `app.config.bus`, `app.runtime.start`, `app.database.unavailable` | Builder validation, runtime start, poisoned persistence lock. |
| Vault | `app.vault.exists`, `app.vault.not_found`, `app.vault.locked`, `app.vault.invalid_password`, `app.vault.corrupt`, `app.vault.create_failed`, `app.envelope.conflict` | Lifecycle preconditions, envelope races, failed decodes. |
| Recovery | `app.recovery.invalid_key`, `app.recovery.copy_missing`, `app.recovery.copy_stale`, `app.recovery.set_incomplete` | Unparsable key, absent copy, recovered keys that cannot open a snapshot. |
| Accounts | `app.account.none_connected`, `app.account.master_missing`, `app.account.not_found`, `app.account.exists`, `app.account.credential_missing`, `app.account.not_disconnected`, `app.account.master_move_unavailable` | Connect, remove and Master move preconditions. |
| Files and nodes | `app.file.read`, `app.file.write`, `app.file.not_found`, `app.file.flagged`, `app.node.not_file`, `app.node.not_found` | Local I/O, node lookup, integrity flag. |
| Operations | `app.operation.not_found`, `app.operation.finished`, `app.operation.in_progress`, `app.operation.cancelled` | Registry state and pending journal guards. |
| Sync | `app.sync.rebase_conflict`, `app.sync.paused`, `app.sync.stale_key` | Commit rebase and rotation races. |
| Query, browser and provider | `app.query.limit`, `app.browser.open`, `app.provider.unsupported` | Search limit, browser launch, provider mismatch. |
| Internal | `app.error.code_invalid` | Invalid code construction or a poisoned registry lock. |

Configuration, locked vault, wrong password, invalid recovery key, stale recovery copy, no account, missing credential, unsupported provider, cancellation, query limit and browser errors are `UserActionRequired`. Runtime start, create failure, invalid code and persistence unavailable are `Bug`; existence, envelope, account, operation and sync races are `Conflict`. Missing vault, copy, account, file, node and operation are `NotFound`; corrupt vault and flagged file are `Integrity`; file read/write are `Transient`. Every wrapped error keeps its own kind.

Callers:

- `dispatch` turns a command error into `RequestEvent::Failed(error.to_dto(Some(request_id), vault_id))` and a query error into `QueryReply::Failed`. `to_dto` attaches the request id, the context vault id, a retry delay when the provider or storage error carries one, and a request context field.
- Public `UnifsApp` methods return `Result<_, AppError>` and let the host decide. `recover_interrupted` propagates storage and database failures; an undecodable pending entry does not abort the run.
- `OperationRegistry::finish` replaces a cancelled operation's terminal event with `app.operation.cancelled`, and replaces the terminal event with the failure of recording mutation completion when that write fails (typically `app.database.unavailable`).
- Best-effort cleanups handle failures and continue: credential rollback restores the previous value, compaction logs its failure, and orphan part deletion records what it skipped.
- `ConfigWarning` is not an error. Configuration problems are reported as warnings and the defaults stay in place.

## Configuration and features

Cargo features: none. The crate exposes no feature flags. Dev-dependencies enable `credstore/test-util` and `testkit/test-util` for tests only.

Builder options:

| Method group | Effect |
| --- | --- |
| `with_config`, `with_cache_dir`, `with_password_at_launch` | Runtime configuration, thumbnail cache directory (default `temp_dir/unifs-cache`), and whether the key blob may be stored in the credential store. |
| `with_database_path`, `with_local_database` | Database file (or in-memory) and the local-profile schema flavor. |
| `with_provider_factory`, `with_gdrive` | Injected factory, or GDrive credentials used to build one. |
| `with_clock`, `with_rng`, `with_files`, `with_browser`, `with_video_decoder`, `with_credstore` | Port injection. Unset ports fall back to the `System*` implementations and the platform keyring. |
| `with_bus_capacity(commands, queries, events)` | Channel sizes; defaults are 64, 64 and 256; zero is rejected. |

Configuration keys read from `config.toml` by `crates/app/src/config_file.rs::parse_config`. Types are TOML integers.

| Key | Type |
| --- | --- |
| `argon2.memory_kib`, `argon2.iterations`, `argon2.parallelism` | U32 |
| `container.segment_size` | U32 |
| `transport.piece_size`, `transport.concurrency_per_account`, `transport.max_retries` | U32 |
| `transport.backoff_base`, `transport.backoff_cap` | U64 |
| `placement.headroom` | U64 |
| `sync.poll_interval` | U64 |
| `orphan.safety_window` | U64 |
| `compaction.max_records`, `compaction.keep_snapshots` | U32 |
| `compaction.max_age` | U64 |
| `compression.zstd_level` | I32 |
| `thumbnail.max_edge`, `bus.progress_max_rate` | U32 |
| `vault.decode_limit_bytes`, `vault.object_limit_bytes` | U64 |

Other keys are read outside that table: `gdrive.client_id` and `gdrive.client_secret` (strings; both non-empty to form a `GDriveConfig`), and `local.authorize_delay_ms` (U64, default 3000, maximum 3,600,000).

Parsing rules: unknown keys are ignored; a wrong TOML type or an out-of-range value becomes a `ConfigWarning` and the key is dropped; a `transport.backoff_base` greater than `transport.backoff_cap` drops both keys with `support.config.relation_violation`; a parse failure or final validation failure falls back to `AppConfig::defaults`. Platform config paths: `APPDATA/Unifs` on Windows, `~/Library/Application Support/Unifs` on macOS, `$XDG_CONFIG_HOME/unifs` or `~/.config/unifs` elsewhere.

Tunable constants in code:

| Constant | Value | Where |
| --- | --- | --- |
| `DEFAULT_COMMAND_CAPACITY`, `DEFAULT_QUERY_CAPACITY`, `DEFAULT_EVENT_CAPACITY` | 64, 64, 256 | `builder/mod.rs` |
| `MAX_OPERATIONS` | 512 | `ops.rs` |
| `PAGE_SIZE` | 1000 objects per provider page | `objects.rs` |
| `READ_CHUNK` | 8 MiB | `objects.rs` |
| `DOWNLOAD_CHUNK_MAX` | 16 MiB | `files/download.rs` |
| `MAX_ROTATION_CONVERGENCE` | 8 rounds | `vault_rotation.rs` |
| Minimum poll wait | 50 ms | `sync_task.rs` |
| `LOCAL_AUTHORIZE_DELAY_DEFAULT_MS`, `LOCAL_AUTHORIZE_DELAY_MAX_MS` | 3000, 3,600,000 | `config_file.rs` |

## Testing

Inline unit tests live beside their modules (`crates/app/src/*/tests.rs`, `crates/app/src/unit_tests.rs`). Integration tests drive the public `UnifsApp` through a real `CoreHandle`; none of them touches the UI.

| Test binary | Coverage |
| --- | --- |
| `tests/core_bus.rs` and `tests/core_bus/*` | Command and query behavior over the bus: vault lifecycle, file transfers, journal commit, restart recovery, account migration, builder edges. |
| `tests/bootstrap_onboarding.rs` | Pre-vault account connect, credential rebind during creation, credential rotation and fault repair. |
| `tests/bootstrap_removal.rs` | Removing accounts before and after a vault exists, credential cleanup and rollback. |
| `tests/bootstrap_restart_reconnect.rs` | Restart restore, deferred accounts, locked-vault reconnect. |
| `tests/connect_rollback.rs`, `tests/connect_cancel.rs` | Credential and runtime rollback on failed or cancelled connects. |
| `tests/commit_verification.rs` | Commit verification against foreign rotations, password changes, gaps and compaction. |
| `tests/builder_edges.rs`, `tests/local_provider.rs` | Builder validation, provider identity checks, local database mode. |
| `tests/log_gate.rs` | Asserts that logs never contain passwords, keys or file paths, and that swallowed failures are still logged with codes. |

The harness in `crates/app/tests/common/mod.rs` builds an app with a `ManualClock`, a fixed-seed RNG, a `MemoryCredStore`, an in-memory `LocalFiles`, a recording browser and the `provider-local` mock factory. It exposes `submit`, `submit_and_wait`, `wait`, `query` and `restart` (which rebuilds the app over the same database, clock, factory, credstore and files). `tests/support/bootstrap_*.rs` provide smaller rigs with fault-injecting providers and credential stores. Journal-injection tests use `app::encode_storage_journal` and `app::encode_key_journal_payload` to write crafted entries into the database and then call `UnifsApp::recover_interrupted`.

Run the crate's tests with:

```sh
cargo nextest run -p app
```

Filter by name with a nextest expression, for example `cargo nextest run -p app -E 'test(rotation)'`. The crate is covered by the workspace gate in `AGENTS.md`: format check, clippy with `-D warnings`, tests, `cargo deny`, and the dependency-rule script.

## Gotchas

- **In-memory mode changes query behavior.** `QueryContext` exists only when `with_database_path(Some(path))` is used. With an in-memory database every query locks `CoreState` and waits behind the running command.
- **`QueryContext` is a snapshot.** Its vault id, session state and flag reasons are refreshed at build time and after mutating commands only. `UnlockVault`, `UnlockWithRecoveryKey`, `DownloadFile` and cancellations are not mutations, so a query served from the context can report the previous session state or miss a just-set flag until the next mutation.
- **The mutation set is fixed.** `UnlockVault`, `UnlockWithRecoveryKey`, `DownloadFile` and `CancelOperation` are not mutations: they emit no sync-state change and are not recorded as completed, so a retried request id after restart can run again. Every other command is treated as a mutation.
- **A long command blocks polling.** Both the command worker and the sync task take the same `CoreState` mutex. A large upload or download stalls sync and all core-backed queries until it finishes.
- **Replay beats execution.** Reusing a request id returns the cached terminal event even if the caller intended a new operation. The registry trims the oldest terminal entries down to 512; running entries are never evicted, so the map can exceed that cap.
- **Commit loops while other devices keep winning.** It retries after a lost revision race only when it makes progress; it returns `app.sync.rebase_conflict` when progress stops. Rotation convergence is different: it gives up after eight rounds with `app.sync.paused`.
- **Rotation resume depends on exact journal strings.** `rotation_step` maps seven fixed strings to steps and unknown values to 0. Adding or renaming a state requires updating that function, or a restart repeats the rotation from the beginning.
- **The File Key is never rotated.** Rotation replaces the Vault Key only; `file_keys()` is copied unchanged into the dual and single envelopes. An exposed File Key stays usable.
- **Recovery completeness is reported, not enforced.** Five copies are created and the reported count comes from listing and from the stored lookup list. Fewer copies still unlock.
- **Three variant codes are declared but unused.** `app.config.provider`, `app.vault.create_failed` and `app.recovery.set_incomplete` exist in `AppError` and its catalog test, but no flow in `src/` constructs them.
- **Mirror and compaction failures are invisible to the command.** `after_commit` discards mirror failures without logging and logs only compaction failures; both return success. The only state exposed is `UnifsApp::backup_behind`.
- **Shutdown is best-effort.** `UnifsApp::shutdown` signals, aborts the service and sync tasks, and shuts the runtime down in the background without waiting for an in-flight command.
- **Public recovery and maintenance helpers are not wired into the UI.** `recover_interrupted`, `resume_password_change`, `resume_rotation`, `rollback_recovery_replacement`, `scan_orphans` and `backup_behind` are exercised by `app` tests only; `desktop` and `ui-gpui` do not call them.
- **Database flavor is not checked against provider identity.** `with_local_database(true)` combined with a cloud factory (or the reverse) is accepted at build time and fails later with a generic database error instead of `app.provider.unsupported`.
- **Duplicate account detection is not full case folding.** `accounts::same_display_identifier` normalizes NFC twice and lowercases; identifiers that differ only under Unicode case folding are treated as distinct.
- **The vault object limit is enforced with a bounded overshoot.** `download_object` appends a chunk before comparing against `vault.object_limit_bytes`, so a rejected object can add up to the 8 MiB read chunk to memory before returning `app.vault.corrupt`.

# app

## Purpose

`app` is the core runtime of Unifs. It builds the tokio runtime, the bus endpoints, `CoreState` and the background sync task, and it implements every command and query behind the bus. It does not implement crypto, container, placement or vault-format algorithms itself: those live in the engine crates it calls. It is not a UI or a provider adapter. It also owns `bootstrap_daemon`, the composition-root logic that `daemon`'s `unifsd` process calls.

```mermaid
flowchart LR
    APP["app: core runtime"] --> B["builds tokio runtime, bus,<br/>CoreState, sync task"]
    APP --> C["implements every command and query"]
    APP --> BR["bootstrap_daemon for unifsd"]
    APP -.->|"delegates algorithms"| ENG["engine crates: crypto, vault, storage, sync, vfs, media"]
    APP -.->|"not"| UI["UI"]
    APP -.->|"not"| PROV["provider adapter logic"]
```

## Position in the workspace

- Depends on every engine crate ([`types`](types.md), [`support`](support.md), [`protocol`](protocol.md), [`provider-api`](provider-api.md), [`oauth-kit`](oauth-kit.md), [`credstore`](credstore.md), [`crypto`](crypto.md), [`vault`](vault.md), [`db`](db.md), [`media`](media.md), [`storage`](storage.md), [`sync`](sync.md), [`vfs`](vfs.md)) and on both provider implementations ([`provider-gdrive`](provider-gdrive.md) as production wiring, [`provider-local`](provider-local.md) used by the `dev-local-provider` bootstrap and by integration tests).
- External dependencies are `tokio` (multi-thread runtime, sync, time), `async-channel` and `async-broadcast` for the bus, `reqwest` with rustls for the GDrive factory, `ciborium` for journal payloads, `serde`, `toml`, `thiserror`, `tracing`, `uuid` and `getrandom`.
- Workspace crates that depend on `app` are `daemon`, `ipc`, and the `ui-cli` / `ui-nsh` test harnesses. Production clients talk to `app` only through IPC.
- It exists because the dependency rules stop every engine crate from depending on a provider implementation, and stop the UI from depending on the core. `app` is the one place where engines, adapters, providers and ports meet. `scripts/check-dependency-rules.sh` lists `app` outside the `ENGINE` set for exactly this reason.

```mermaid
flowchart LR
    ENG["engine crates"] -->|"must not depend on providers"| A["app: the only meeting point"]
    UI["UI crates"] -->|"must not depend on the core"| A
    A --> DAEMON["daemon and ipc"]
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
| `config_path`, `load_config`, `load_config_from`, `data_dir` | [fn.config_path.html](../api/app/fn.config_path.html), [fn.load_config.html](../api/app/fn.load_config.html), [fn.load_config_from.html](../api/app/fn.load_config_from.html), — | Locate the config file and data directory, then read and validate the configuration. |
| `bootstrap_daemon`, `BootstrapResult` | — | Load configuration and build the daemon app; returns the app and the configuration warnings. |
| `RecoveryReport` | [struct.RecoveryReport.html](../api/app/struct.RecoveryReport.html) | Counts of repairs performed by `UnifsApp::recover_interrupted`: released reservations, rolled-back uploads, resumed deletes, recovered relocations and journal entries whose recovery failed (`errors`). |
| `encode_storage_journal`, `encode_key_journal_payload` | [fn.encode_storage_journal.html](../api/app/fn.encode_storage_journal.html), [fn.encode_key_journal_payload.html](../api/app/fn.encode_key_journal_payload.html) | Encode journal payloads; used by tests to inject or corrupt journal entries. |
| `sleep_ms` | [fn.sleep_ms.html](../api/app/fn.sleep_ms.html) | Tokio sleep helper exported for composition roots; used for the local provider authorize delay. |

`CoreState`, `OperationRegistry`, `VaultStore`, `QueryContext`, `RebindSession` and every flow module are crate-private. Their behavior reaches the UI only through commands, queries and `GlobalEvent` values.

## Module map

`crates/app/src/lib.rs` declares the module tree. Everything is private except the re-exports listed above.

```mermaid
flowchart TB
    subgraph ENTRY["Entry and orchestration"]
        bootstrap
        builder
        dispatch
        commands
        queries
    end
    subgraph FLOWS["Vault, account and file flows"]
        vault_flow
        vault_create
        vault_rebuild
        vault_recovery
        vault_rotation
        vault_rebind
        master_move
        migration
        files
        accounts
    end
    subgraph STATE["State, persistence and background work"]
        state
        ops
        commit
        objects
        storage_adapters
        journal_codec
        recovery
        maintenance
        backup
        compaction
        sync_flow
        sync_task
    end
    subgraph SUPPORT["Support"]
        config_file
        error
        ports
        progress
        ids
        sleep
        vault_common
    end
    ENTRY --> FLOWS
    FLOWS --> STATE
    STATE --> SUPPORT
```

| Module | Role |
| --- | --- |
| `accounts` | Connect, reconnect, disconnect and removal flows; `ConnectHost` bridges the browser, cancel flag and clock to `provider_api::AuthHost`. |
| `backup` | Mirrors vault and recovery objects from Master to Backup (`prepare`, `run`, `finish`). |
| `bootstrap` | `bootstrap_daemon`: loads config, builds the provider factory (dev-local under the feature), opens the on-disk database and returns `BootstrapResult`. |
| `builder` | `UnifsAppBuilder`, `UnifsApp`, bus capacities and port defaults. |
| `commands` | The `protocol::Command` match that calls flow modules. |
| `commit` | `commit_ops`, record encode/decode, revision race resolution, `apply_record` and `after_commit`. |
| `compaction` | Snapshot and record compaction; `prepare` returns early while a rotation is open. |
| `config_file` | `config.toml` and data-directory paths, parsing into `AppConfig` plus GDrive credentials, local authorize delay and `ConfigWarning`s. |
| `dispatch` | Bus service loop, the single command worker, replay, cancellation and query handling. |
| `error` | `AppError` catalog with codes, kinds, retry delays and `to_dto`. |
| `files` | Upload, download, local I/O adapters and metadata mutations. |
| `ids` | UUID generation from the injected RNG and derived operation/request ids. |
| `journal_codec` | Storage and key journal payload encoding/decoding. |
| `maintenance` | Post-command backup and compaction passes driven by `backup_due` and `compaction_due`. |
| `master_move` | Moves the Master role to another account and removes the old Master. |
| `migration` | Relocates a removed secondary account's parts and journals the move. |
| `objects` | `VaultStore`: vault and recovery object listing, upload, download and size limits. |
| `ops` | `OperationRegistry`: replay cache, cancellation flags, progress, labels and completion persistence. |
| `ports` | Injectable clock, RNG, files, browser and video decoder, plus the `System*` implementations. |
| `progress` | `BusProgress` and `BusFlags` adapters from storage progress and flag events to the bus. |
| `queries` | Query execution over `QuerySource`, and `QueryContext` for the second database connection. |
| `recovery` | Journal recovery (`recover_interrupted`) and upload-commit resolution. |
| `sleep` | `sleep_ms`, the exported tokio sleep helper. |
| `state` | `CoreState`, `CoreSettings`, session, accounts, key journal and launch restore. |
| `storage_adapters` | Storage ports over the database (`DbStoragePorts`), account spaces and captured commits. |
| `sync_flow` | One poll split into `prepare`, `plan` and `apply`. |
| `sync_task` | The background poll loop with offline tracking. |
| `vault_common` | Shared Argon2 policy helpers, event emitters and `VaultStore` construction. |
| `vault_create` | Create-vault steps: context, preparation, upload and finalization. |
| `vault_flow` | Command-level vault entry points: create, unlock, password change, recovery and rotation. |
| `vault_rebind` | `RebindSession` credential migration with commit, finalization and rollback. |
| `vault_rebuild` | Envelope discovery, snapshot selection, change-record replay and projection rebuild. |
| `vault_recovery` | Recovery copies, key journals, password change and recovery-key unlock. |
| `vault_rotation` | Resumable Vault Key rotation state machine and snapshot convergence. |

## How it works

### Building the runtime

`crates/app/src/builder/mod.rs::UnifsAppBuilder::build` performs the wiring in one pass:

```mermaid
flowchart LR
    A["UnifsAppBuilder"] --> B{"bus capacity zero?"}
    B -->|yes| E1["app.config.bus"]
    B -->|no| C["resolve provider factory"]
    C --> D{"local database without a Local provider?"}
    D -->|yes| E2["app.provider.unsupported"]
    D -->|no| F["fill port defaults"]
    F --> G["open Database"]
    G --> H["tokio multi-thread runtime"]
    H --> I["command and query channels plus GlobalEvent broadcast"]
    I --> J["OperationRegistry with optional persistence"]
    J --> K["CoreState::new restores accounts and launch session"]
    K --> L["spawn dispatch::serve and sync_task::run"]
    L --> M["UnifsApp"]
```

1. Validate the three bus capacities; zero returns `app.config.bus`.
2. Resolve the provider factory: an injected factory wins; otherwise a `GDriveConfig` is turned into a `GDriveFactory` with a rustls `reqwest` client; empty client id or secret, or a failed HTTP client build, returns `app.config.gdrive`.
3. When `with_local_database(true)` is set, the resolved provider must identify as `ProviderId::Local`; anything else returns `app.provider.unsupported`.
4. Fill defaults for clock, credential store, RNG, files and browser. The default credential store is the platform keyring (`KeyringCredStore`); `UnifsAppBuilder::in_memory()` substitutes an in-memory store.
5. Open the database at the configured path, or in memory. `with_local_database` selects the local-profile flavor.
6. Build the tokio multi-thread runtime.
7. Create a bounded command channel, a bounded query channel and a `GlobalEvent` broadcast with overflow enabled.
8. Open a second `Database` handle for the query context when a database path exists, and register the operation registry with persistence.
9. Build `CoreState`, which restores accounts, pending accounts, deferred accounts, device id and, unless `password_at_launch` is set, an already unlocked session from the stored key blob.
10. Spawn `dispatch::serve` and `sync_task::run`, wrap the command sender, query sender and event receiver in `CoreHandle`, and return `UnifsApp`.

`UnifsAppBuilder::new` uses bus capacities 64/64/256; `daemon()` uses 128/128/512 and is what `bootstrap_daemon` builds. `UnifsApp` owns all of it. `handle()` clones the `CoreHandle`, `protocol_version()` reports the bus protocol version; `shutdown()` signals the watch channel, aborts the two tasks and shuts the runtime down in the background; `Drop` calls `shutdown()`.

### Serving the bus

The dispatch task routes commands, queries and shutdown signals to their owners.

```mermaid
graph LR
    UI[ui-cli] -- submit --> CC[(command channel)]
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
- The worker thread runs `run_command` for one command at a time: send `Accepted`, check cancellation, mark the operation running, emit a sync-state event for mutations, execute the command, finish the registry entry, emit the sync-state event again, run due maintenance, refresh the query context and send the terminal event. A cancelled command skips maintenance and the query-context refresh. Flows take the `CoreState` lock per phase and release it around provider I/O, so a transfer does not hold the lock for its whole duration.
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

| Command | Entry point |
| --- | --- |
| `ConnectAccount` | `accounts::connect_guard` → `accounts::authorize` → `accounts::connect_finish` |
| `DisconnectAccount` | `accounts::disconnect` |
| `RemoveAccount` | `accounts::remove_account` (bootstrap removal, `master_move`, `migration` or `finish_removal`) |
| `CreateVault` | `vault_flow::create` |
| `UnlockVault` | `vault_flow::unlock_prepare` / `unlock_discover` / `unlock_start` / `unlock_download` / `unlock_finish` |
| `UnlockWithRecoveryKey` | `unlock_with_recovery_prepare` / `_publish` / `_start` / `_download` / `_finish` |
| `ChangePassword` | `vault_flow::change_password_start` / `_publish` / `_finish` |
| `RegenerateRecoveryKeys`, `ConfirmRecoveryKeysSaved`, `AcknowledgeRecoveryKeys` | `vault_flow::regenerate_recovery`, `confirm_recovery_keys`, `acknowledge_recovery_keys` |
| `RotateVaultKey` | `vault_flow::rotate_search` / `rotate_discover` / `rotate_prepare` / `rotate_run` / `rotate_finish` |
| `UploadFiles`, `DownloadFile` | `files::upload_files`, `files::download_file` |
| `CreateFolder`, `Rename`, `Move`, `Delete`, `SetEncryptionDefault` | `files::create_folder`, `rename`, `move_node`, `delete`, `set_encryption_default` |
| `CancelOperation` | operation registry (handled inline by `dispatch` for new requests) |
| `LabelOperation` | operation registry label |

Each handler re-checks the session or vault state it needs, so there is no separate pre-dispatch guard table. Multi-phase commands such as unlock, password change, rotation and connect release the state lock between phases.

### Committing to the vault

Every local change becomes a change record through `crates/app/src/commit.rs::commit_ops`:

```mermaid
flowchart TB
    A["VaultOps"] --> B{"sync_paused?"}
    B -->|yes| E1["app.sync.paused"]
    B -->|no| C{"operations empty?"}
    C -->|yes| E2["sync projection error"]
    C -->|no| D["apply contiguous winners and rebase"]
    D --> F["prepare record at the base revision"]
    F --> G["encode under the Vault Key version and check the decode limit"]
    G --> H["mark the upload journal VaultCommitInFlight"]
    H --> I["upload the change record"]
    I --> J["verify the envelope head"]
    J -->|stale, key known| K["delete the object, re-encode and re-upload"]
    J -->|stale, key unknown| E3["app.sync.stale_key"]
    K --> L["resolve the revision race"]
    J --> L
    L -->|won| M["apply_record, applied log, sync state"]
    L -->|lost| N["delete the loser, apply the winner, rebase and retry"]
    N --> D
    M --> O["after_commit marks backup_due and compaction_due"]
```

1. Refuse when `sync_paused` is set (`app.sync.paused`) or the operation list is empty.
2. Load the Key Envelope keys and the Master Vault store.
3. Apply any contiguous newer change records, rebasing the pending operations against each one. A non-mergeable plan returns `app.sync.rebase_conflict`.
4. Prepare the change record at the current vault revision under the current Vault Key version, encode it, and check it against `vault.decode_limit_bytes`.
5. For uploads, mark the upload journal `VaultCommitInFlight` with the record name before the upload, so recovery can resolve the commit.
6. Upload the record.
7. Verify the published key version against the newest envelope and snapshot. If another device rotated the vault first, delete the stale object and re-encode under the newer key; if that key is not in the keyring, return `app.sync.stale_key`. A missing key when the keyring already holds a newer version also returns `app.sync.stale_key` before encoding.
8. Resolve the revision race. On a win, apply the record locally. On a loss, delete the losing object, apply the winner, rebase and retry. No progress plus a lost race returns `app.sync.rebase_conflict`.
9. `after_commit` only sets `backup_due` and `compaction_due`. The dispatch loop then calls `maintenance::run`, which performs the backup pass (mirroring vault and recovery objects to the Backup account) and the compaction pass. A backup failure sets `backup_behind` and is logged at debug; a compaction failure is logged at warn. Neither fails the command.

`apply_record` applies the decoded record to the in-memory `VaultState` and to the database projection, writes returned thumbnails into the cache directory, and updates the applied log separately.

### Vault lifecycle flows

```mermaid
stateDiagram-v2
    [*] --> NoVault
    [*] --> Locked: vault persisted, no launch session
    [*] --> Unlocked: key blob restored at launch
    NoVault --> Unlocked: CreateVault
    Locked --> Unlocked: UnlockVault or UnlockWithRecoveryKey
    Unlocked --> Unlocked: ChangePassword, RotateVaultKey, recovery regeneration
    Unlocked --> Unlocked: Master move, secondary removal
```

**Create.** `crates/app/src/vault_flow.rs::create` requires no session and no persisted vault, and at least one pending or connected account. An empty password is refused with `app.vault.password_required` before the flow starts. The first pending account in `pending_order` becomes Master, the next becomes Backup, the rest Secondary. A `RebindSession` moves bootstrap credentials to vault-scoped slots. `prepare_fresh_vault` then runs these steps:

1. Check that the Master account's vault and recovery locations are empty (`app.vault.exists` otherwise).
2. Generate a Vault Key and a File Key at version 1, and seal the Key Envelope at revision 1.
3. Generate five recovery keys.
4. Build the root `Unifs` folder, the account records and a snapshot at revision 0.
5. Mark the recovery set unacknowledged.
6. Upload the envelope, the sealed recovery copies and the snapshot.
7. Initialize the local database from the snapshot and save the keyring. Any failure deletes the uploaded objects and rolls the rebind back. `publish_created` installs the session and applied log, finishes the rebind, marks the backup pass due and emits `VaultUnlocked`, `RecoveryStatusChanged` and `SyncStateChanged`.

**Unlock.** `discover_envelope` lists Key Envelopes on the Master account when a vault id is known, otherwise on every pending and connected account sorted by id. Envelopes are tried newest revision first. A wrong password on an existing envelope returns `app.vault.invalid_password`; no envelope returns `app.vault.not_found`.

**Rebuild.** `crates/app/src/vault_rebuild.rs` finds the newest snapshot that decrypts with the keyring, starts a `RebindSession` restricted to the accounts in that snapshot (a pending account missing from it is first matched to a snapshot account by display identifier), and replays change records from `snapshot.revision + 1` until a gap or an undecodable record. A gap sets `truncated`, and the unlock still succeeds but emits `SyncState::Conflict`. `db.rebuild_with_sync_state` writes the projection; returned thumbnails are written to the cache.

**Unlock with a recovery key.** `prepare_recovery_unlock` parses the key, derives its lookup, finds a matching recovery copy on a candidate account and opens it. An empty new password is refused with `app.vault.password_required`. It verifies that the recovered keys still open a current snapshot (`app.recovery.copy_stale`), then publishes a new envelope under the new password with the same keys. It generates a new recovery set, journals the new and previous lookups, uploads the copies and journals `new_copies_uploaded`. The unlock flow then rebuilds from cloud, deletes older envelopes, and reports five copies present.

**Password change.** `vault_recovery::change_password_publish` opens the newest envelope to verify the password, journals `started`, then tries up to three times: re-read the newest envelope, seal the same keys under the new password at the next revision, publish it, and treat an `app.envelope.conflict` as a retry. An empty new password is refused with `app.vault.password_required`; the current password is verified as given, so an empty current password is simply a wrong password. `change_password_finish` re-checks the session envelope revision and key version, discarding the upload and returning `app.envelope.conflict` if either moved. On success it deletes older envelopes, updates the session envelope revision, saves the keyring, updates sync state and finishes the journal.

**Recovery set regeneration.** `regenerate_recovery` refuses while another `RecoverySetReplacement` journal is pending. It generates five new keys, journals the new and previous lookups, uploads the new copies, and stops at `new_copies_uploaded`. The user must confirm with the new keys; `confirm_recovery_keys` checks that every new copy exists, deletes the previous copies, replaces the lookup list, marks the journal done, and marks the recovery set acknowledged. `rollback_recovery_replacement` on `UnifsApp` is accepted only at `new_copies_uploaded`: it deletes the new copies and marks the journal failed, while any other pending state returns `app.operation.in_progress`.

**Vault Key rotation.** `crates/app/src/vault_rotation/rotate.rs::rotate_inner` is a resumable state machine keyed by the journal state string:

| Journal state | Step |
| --- | --- |
| `started` | 1 |
| `dual_key_envelope_uploaded` | 2 |
| `new_snapshot_written` | 3 |
| `old_key_objects_removed` | 4 |
| `single_key_envelope_uploaded` | 5 |
| `rotation_finished` | 6 |
| `recovery_set_replaced` | 7 |

1. Open the newest envelope with the password; a wrong password stops before any change.
2. At step 0, pass `sync::rotation_guard`, journal `started`, and commit `PendingOpSet` and `RotationStarted`.
3. Up to step 1, generate the next key version and publish a dual-key envelope at the next envelope revision.
4. Up to step 3, write a snapshot under the new key, apply newer change records, and rewrite the snapshot until no newer record remains, at most `MAX_ROTATION_CONVERGENCE` (8) rounds. Non-contiguous revisions, a missing winner or hitting the round limit return `app.sync.paused`. Then delete other snapshots and every record at or below the new revision.
5. Up to step 4, publish a single-key envelope at the revision after the dual envelope.
6. Up to step 5, commit `PendingOpCleared` and `RotationFinished`.
7. Re-check the session: if the envelope revision advanced or the vault revision changed during the run, discard the uploaded single-key envelope, roll the journal back and return `app.envelope.conflict`.
8. Delete every other envelope, apply the records the rotation wrote, install the rotated session state, save the dual keyring, store the new recovery lookups (journal `recovery_set_replaced`) and finish the journal (`done`), then save the single keyring, mark the recovery set unacknowledged, mark the backup pass due and emit recovery and sync events.

Resumption uses `UnifsApp::resume_rotation`, which reads the pending `VaultKeyRotation` journal and unlocks first when the session is gone or the journal step is past 3.

**Master move.** `crates/app/src/master_move.rs::remove_master` refuses unless the account is Master, holds no parts, and another active account with a runtime provider exists (the lowest account id wins). It also refuses while another `MasterAccountMove` journal is pending. It journals `started:<target>`, copies every vault and recovery object to the target (skipping an existing object of the same size, verifying size and, when the provider returns one, the MD5), journals `copied`, commits the role swap (`roles_committed`), then copies and deletes the old Master's objects in up to three rounds. It removes the account through `finish_removal`, journals `done` and refreshes the sync state. Any failure abandons the journal and clears the in-progress flag.

**Secondary removal.** `crates/app/src/migration/mod.rs::remove_secondary` refuses while another migration journal is pending. With no parts on the account it goes straight to `finish_removal`. Otherwise it plans a placement across the remaining accounts, reserves space, streams each part from the source account while verifying metadata, length and app hash, splits it into segments on destination accounts, commits the new `PartsSet` per file, deletes the old objects, releases reservations and finishes the relocation journal, then removes the account. On a failure inside the copy step it deletes copied segments, releases reservations and applies `Rollback`. If the projection changed before the commit it also rolls back and returns `app.operation.in_progress`. A `commit_ops` failure is resolved against the vault first: when the intended change record is present it continues as committed and finishes the journal and cleanup, and only an absent record rolls back the unreferenced copied parts, the journal and the reservations.

### Accounts

```mermaid
flowchart TB
    C["ConnectAccount"] --> G["connect_guard"]
    G --> A["authorize via ConnectHost"]
    A --> F["connect_finish"]
    F -->|new| CN["store credential, commit AccountAdded or register pending"]
    F -->|reconnect| RC["restore credential and runtime, commit AccountUpdated or AccountAdded"]
    R["RemoveAccount"] --> RB{"vault exists?"}
    RB -->|no| BS["remove_bootstrap"]
    RB -->|yes| RL{"Master or holds parts?"}
    RL -->|Master| MM["master_move::remove_master"]
    RL -->|holds parts| MG["migration::remove_secondary"]
    RL -->|otherwise| FR["finish_removal"]
```

`accounts::connect_guard` resolves the factory, rejects a mismatched provider and checks whether a locked vault may still be repaired. `accounts::authorize` then runs provider authorization through a `ConnectHost` that bridges the injected browser, the command's `CancelFlag` and the clock; it checks cancellation after authorization and after reading account info. `accounts::connect_finish` either reconnects an existing account or connects a new one: it re-checks the provider, rejects a duplicate display identifier across runtimes, pending accounts and the database (`app.account.exists`), stores the OAuth credential in the vault-scoped slot when a vault exists or in the bootstrap slot otherwise, and then either commits `AccountAdded` or registers a pending account.

Reconnect is allowed when the account is `Disconnected`, when its provider cannot be restored, or when the vault is locked and the account is active. It stores the new credential, deletes a stale bootstrap credential, and commits `AccountUpdated` or `AccountAdded`. Any failure restores the previous credential, runtime provider, locations, pending entry and deferred entry.

`accounts::remove_account` routes to bootstrap removal before a vault exists, to `master_move` for the Master, to `migration` when the account holds parts, and to `finish_removal` otherwise. `finish_removal` deletes both credential slots first, commits `AccountRemoved`, and restores the credentials if the commit fails.

### Uploads and downloads

```mermaid
flowchart LR
    A["UploadFiles"] --> B["prepare: file-name MIME, prefix media, thumbnail"]
    B --> C["commit Pending node"]
    C --> D["storage::upload_stream"]
    D -->|ok| E["commit PartsSet + NodeUpdated Complete + ThumbnailSet"]
    D -->|error| F["commit NodeDeleted and return the mapped error"]
    E --> G["resolve a failed commit, then finish the upload journal"]
    H["DownloadFile"] --> I["validate node and parts"]
    I --> J["storage::download_to into destination.unifs-part"]
    J -->|ok| K["sink finish, then rename"]
    J -->|flagged| L["mark Flagged, remove temp, return app.file.flagged"]
```

Upload (`crates/app/src/files/upload.rs`) validates the parent folder and encryption mode. For each path it then:

1. Guesses the MIME type from the file name and reads a prefix of `transport.piece_size` bytes for media metadata.
2. Renders an image thumbnail, or asks the video decoder for a frame.
3. Creates a `Pending` node and commits it.
4. Derives the per-file key from the File Key when the mode is `Encrypted`.
5. Runs `storage::upload_stream` with adapters for the journal, reservations, hashing, the container transform, progress and retry.

On success it commits `PartsSet`, `NodeUpdated(Complete)` and an optional `ThumbnailSet` through `commit_ops_for_upload`, resolves the commit if that fails, and finishes the upload journal. A storage, provider or cancellation failure rolls back the upload and commits a `NodeDeleted` for the `Pending` node. When the final commit fails, `resolve_upload_commit` checks the cloud: a committed record is accepted; an absent one keeps the parts for the orphan scan, aborts the journal and returns the error, leaving the `Pending` node in place.

Download (`crates/app/src/files/download.rs`) rejects folders and `Pending` or `Deleting` nodes, loads the part list and derives the per-file key from the File Key, writes to `<destination>.unifs-part` through `storage::download_to` with a chunk size of `min(transport.piece_size, 16 MiB)`, and renames the file only after the sink finishes. A flagged part records the reason, removes the temp file, marks the node `Flagged`, commits that change and returns `app.file.flagged`.

Progress reaches the UI through `BusProgress`: it updates the operation registry, coalesces events at `bus.progress_max_rate`, sends `RequestEvent::Progress` and broadcasts `GlobalEvent::OperationProgress`. Flags are broadcast as `GlobalEvent::FileFlagged`.

### Sync polling

`crates/app/src/sync_task.rs::run` sleeps for `sync.poll_interval` (at least 50 ms) or exits on shutdown, then runs one poll on a blocking thread. `sync_flow::prepare` skips the poll when there is no session or when a rebuild, rotation, Master move or migration is in progress. Otherwise it builds a `PollSnapshot` (Master Vault store, applied log, pause flag, rotation observation, current time, poll interval, keyring, decode limits and the newest snapshot revision), `sync_flow::plan` runs `sync::plan_poll` and downloads/decrypts the records it selects, and `sync_flow::apply` executes the planned actions.

```mermaid
flowchart TB
    S["sync_task::run"] --> W["sleep poll_interval, min 50 ms"]
    W --> Z{"session present and no background work?"}
    Z -->|no| S
    Z -->|yes| P["sync_flow::prepare snapshot"]
    P --> Q["sync_flow::plan: sync::plan_poll"]
    Q --> A["sync_flow::apply actions"]
    A --> R1["PauseForRotation / ResumeAfterRotation"]
    A --> R2["Apply: decode, apply_record, applied log, Idle"]
    A --> R3["Rebuild: snapshot, replay, rebind, publish"]
    A -->|error| O["emit Offline and keep the loop alive"]
    A --> M["maintenance::run_backup"]
    O --> M
    M --> S
```

- `PauseForRotation` / `ResumeAfterRotation` set `sync_paused` and emit the matching sync state.
- `Apply` decrypts one record with the key version from its container header, applies it, records it in the applied log, updates sync state, and emits `Idle`.
- `Rebuild` finds the newest snapshot that decrypts, replays change records, begins a rebind, prepares the projection and publishes it. A `SnapshotAhead` reason is logged and emits `Conflict`; a truncated replay also emits `Conflict` from `publish_rebuilt`.

A failed poll is logged with its code and kind, emits `SyncState::Offline`, and the loop continues; a later success emits `Idle` again unless sync is paused for rotation. After each poll that had a session, the task runs `maintenance::run_backup` so a due backup mirror completes outside the command worker. `sync_flow::poll_once` is a test-only helper that chains the three phases.

### Interrupted-operation recovery

`crates/app/src/recovery/mod.rs::recover_interrupted` requires an unlocked session. It releases orphaned reservations, then walks journal entries:

```mermaid
flowchart TB
    A["recover_interrupted"] --> B{"session unlocked?"}
    B -->|no| E["app.vault.locked"]
    B -->|yes| C["release orphaned reservations"]
    C --> D["walk journal entries"]
    D --> U1["applied upload at VaultCommitted or Complete: roll forward"]
    D --> U2["pending upload VaultCommitInFlight: resolve against cloud"]
    D --> U3["other pending upload: roll back"]
    D --> U4["applied upload at RolledBack: sweep leftover parts"]
    D --> D1["pending delete: resume"]
    D --> R1["pending relocation: recover"]
    D --> K1["pending Master move or recovery replacement: abandon"]
    D --> X1["undecodable pending: release and mark failed"]
    U1 --> Z["RecoveryReport"]
    U2 --> Z
    U3 --> Z
    U4 --> Z
    D1 --> Z
    R1 --> Z
    K1 --> Z
    X1 --> Z
```

- An applied upload journal at `VaultCommitted` or `Complete` is rolled forward: the node is completed from the journal parts and `finish_upload` releases reservations and closes the row.
- A pending upload in `VaultCommitInFlight` is resolved against the cloud. If its record exists and won, the record is applied and the upload finished; otherwise the upload is rolled back.
- Other pending uploads are rolled back: sessions are aborted and unreferenced provider objects deleted with retries, then reservations are released, the journal marked applied, and a still-`Pending` node deleted. A cleanup failure is logged, counted in `errors`, and leaves the row pending.
- An applied upload journal at `RolledBack` is swept: without a vault commit record its leftover parts are cleaned up first, then a still-`Pending` node is deleted. Parts referenced by the projection are never deleted.
- A pending delete is resumed through `storage::resume_delete` and the node removed.
- A pending relocation is recovered: if no segment is referenced by the projection, its uploaded segments are deleted, then reservations are released and the journal closed.
- A pending `MasterAccountMove` or `RecoverySetReplacement` journal is abandoned with a warning: the transaction is released and the journal marked failed. Other pending key journals are skipped.
- An undecodable pending entry releases its transaction and is marked failed. Any other entry error is logged and counted in `errors` without stopping the remaining entries.

Recovery is a public entry point on `UnifsApp` (`recover_interrupted`, followed by a maintenance pass). `unifsd` calls it once at startup; the UI never does.

### Queries

`crates/app/src/queries/mod.rs::execute` serves `ListFolder`, `GetFile`, `ResolvePath`, `Search`, `ListAccounts`, `GetStorageStats`, `GetRecoveryStatus`, `GetSettings`, `GetOperations`, `ListOperationsDetailed`, `GetSessionState` and `GetThumbnail`.

```mermaid
flowchart LR
    Q["Query"] --> S{"QueryContext available?"}
    S -->|yes| DB["second Database handle"]
    S -->|no| L["lock CoreState"]
    DB --> X["queries::execute"]
    L --> X
    X --> R["QueryResult or AppError"]
```

Queries hide `Deleting` and `Pending` nodes, cap search at 1 to 1000 results (default 100), and read thumbnails from the cache directory through `LocalFiles`; a missing cache entry yields `None`. `ResolvePath` walks from the nil root node and `GetStorageStats` adds reservation totals per account. `GetSettings` reports the vault encryption default and `password_at_launch`; `GetRecoveryStatus` reads the shared recovery count plus the acknowledged flag.

## Key design decisions

- **One worker thread for commands.** Mutations are serialized, so flows never need cross-command locking inside the vault state. The cost is that one slow upload blocks every other command.
- **The registry is the idempotency layer.** Request ids are the unit of retry: a repeated id gets the cached terminal event instead of running twice, and mutating ids are recorded in the database so a restart still refuses them.
- **Queries can bypass the core lock.** When a database path exists, queries read a second SQLite connection through `QueryContext`. This keeps navigation responsive during long transfers.
- **State is derived, then persisted, then swapped.** `apply_record` computes the next `VaultState`, writes the database projection, and only then replaces the session state; a database failure leaves the session unchanged.
- **Every key change is journaled before it is visible.** Password change, recovery replacement, rotation and Master move write state strings into the journal table and resume from them. The journal is the source of truth for resume, not a step counter in memory.
- **The bootstrap vault id is a temporary credential namespace.** Accounts connected before a vault exists store credentials under a bootstrap id; creation migrates them to the real vault id and clears the bootstrap metadata once no credential remains.
- **Rebinds are a session with rollback.** `RebindSession` separates preparation, credential commit, finalization and rollback so create and rebuild share one credential migration path.
- **Commit verification is optimistic.** A change record can be published before a concurrent rotation is noticed; the head check re-encodes it under the current Vault Key or reports `app.sync.stale_key` instead of publishing unreadable data.
- **The Backup account is a mirror, not a second write path.** After each commit, maintenance copies vault and recovery objects to the Backup account; a mirror failure sets `backup_behind` but never fails the command.
- **Compaction never runs during a rotation.** `compaction::prepare` returns `None` while the session reports an open rotation, because deleting records then would break the rotation's convergence loop.
- **Recovery-key one-time use is enforced by deletion, not cryptography.** New copies are uploaded first and previous copies are deleted only after the user confirms the new set; `rollback_recovery_replacement` can undo an unconfirmed set.
- **Ports are injected, decisions are pure.** Time, randomness, files, browser and video decoding enter through traits; planning and policy live in `storage`, `sync`, `vault`, `vfs` and `media`.
- **Secrets never leave the core through events.** Commands return recovery keys once in `CommandResult`; global events carry ids, states and counts only.

```mermaid
flowchart LR
    D1["one worker thread"] --> P1["no cross-command locking; a slow upload blocks others"]
    D2["registry is the idempotency layer"] --> P2["a repeated id gets the cached terminal event"]
    D3["queries bypass the core lock"] --> P3["navigation stays responsive"]
    D4["derive, persist, swap"] --> P4["a database failure leaves the session unchanged"]
    D5["journal before visible"] --> P5["resume from state strings"]
    D7["commit verification optimistic"] --> P7["re-encode or app.sync.stale_key"]
```

## Errors

`AppError` wraps one error per engine with `#[from]`, so `?` works across crate boundaries. `code()` and `kind()` delegate to the wrapped error or return a fixed `app.*` code. Errors remain private values: `Debug` prints only the code.

| Family | Codes | Cause |
| --- | --- | --- |
| Wrapped engines | codes from `db`, `vault`, `crypto`, `storage`, `sync`, `vfs`, `media`, `provider-api`, `credstore`, `support`, `types`, `protocol` | Propagated unchanged through `AppError`. |
| Configuration and runtime | `app.config.provider`, `app.config.gdrive`, `app.config.gdrive_missing`, `app.config.bus`, `app.runtime.start`, `app.database.unavailable` | Builder validation, runtime start, poisoned persistence lock. |
| Vault | `app.vault.exists`, `app.vault.not_found`, `app.vault.locked`, `app.vault.invalid_password`, `app.vault.password_required`, `app.vault.corrupt`, `app.vault.too_large`, `app.vault.create_failed`, `app.envelope.conflict` | Lifecycle preconditions, envelope races, failed decodes, objects over the size limit, an empty password where one must be established. |
| Recovery | `app.recovery.invalid_key`, `app.recovery.copy_missing`, `app.recovery.copy_stale`, `app.recovery.set_incomplete` | Unparsable key, absent copy, recovered keys that cannot open a snapshot. |
| Accounts | `app.account.none_connected`, `app.account.master_missing`, `app.account.not_found`, `app.account.exists`, `app.account.credential_missing`, `app.account.not_disconnected`, `app.account.master_disconnect_forbidden`, `app.account.master_move_unavailable` | Connect, disconnect, remove and Master move preconditions. |
| Files and nodes | `app.file.read`, `app.file.write`, `app.file.not_found`, `app.file.flagged`, `app.node.not_file`, `app.node.not_found` | Local I/O, node lookup, integrity flag. |
| Operations | `app.operation.not_found`, `app.operation.finished`, `app.operation.in_progress`, `app.operation.cancelled` | Registry state and pending journal guards. |
| Sync | `app.sync.rebase_conflict`, `app.sync.paused`, `app.sync.stale_key` | Commit rebase and rotation races. |
| Query, browser and provider | `app.query.limit`, `app.browser.open`, `app.provider.unsupported` | Search limit, browser launch, provider mismatch. |
| Internal | `app.error.code_invalid` | Invalid code construction or a poisoned registry lock. |

Configuration, locked vault, wrong password, an empty password where one must be established, invalid recovery key, stale or incomplete recovery set, no account, missing credential, missing Master, unavailable Master move, unsupported provider, cancellation, query limit, browser and stale-key errors are `UserActionRequired`. Runtime start, create failure, invalid code and persistence unavailable are `Bug`; existence, envelope, account, operation and sync races are `Conflict`. Missing vault, copy, account, file, node and operation are `NotFound` (a folder passed as a file is `app.node.not_file`, also `NotFound`); corrupt or oversized vault data and flagged files are `Integrity`; file read/write are `Transient`. Every wrapped error keeps its own kind.

```mermaid
flowchart LR
    E["command error"] --> DTO["to_dto: request id, vault id,<br/>retry delay, context"]
    Q["query error"] --> QF["QueryReply::Failed"]
    DTO --> RF["RequestEvent::Failed"]
    R["OperationRegistry::finish"] --> RC["cancelled becomes app.operation.cancelled"]
    R --> RW["failed completion write replaces terminal event"]
    W["ConfigWarning"] --> WN["not an error: defaults stay"]
```

Callers:

- `dispatch` turns a command error into `RequestEvent::Failed(error.to_dto(Some(request_id), vault_id))` and a query error into `QueryReply::Failed`. `to_dto` attaches the request id, the context vault id, a retry delay when the provider or storage error carries one, and a request context field.
- Public `UnifsApp` methods return `Result<_, AppError>` and let the host decide. `recover_interrupted` propagates storage and database failures; an undecodable pending entry does not abort the run.
- `OperationRegistry::finish` replaces a cancelled operation's terminal event with `app.operation.cancelled`, and replaces the terminal event with the failure of recording mutation completion when that write fails (typically `app.database.unavailable`).
- Best-effort cleanups handle failures and continue: credential rollback restores the previous value, compaction logs its failure, and kept upload parts are logged for the orphan scan.
- `ConfigWarning` is not an error. Configuration problems are reported as warnings and the defaults stay in place.

## Configuration and features

Cargo features: `dev-local-provider`, an empty feature that enables the dev-local bootstrap in `bootstrap.rs` (a `provider-local` factory rooted under the data directory, plus the local database flavor). `daemon` forwards it as a feature of the same name. Dev-dependencies enable `credstore/test-util` and `testkit/test-util` for tests only.

Builder options:

| Method group | Effect |
| --- | --- |
| `new`, `in_memory`, `daemon` | Constructors: defaults, defaults plus an in-memory credential store, and defaults plus 128/128/512 bus capacities. |
| `with_config`, `with_cache_dir`, `with_password_at_launch` | Runtime configuration, thumbnail cache directory (default `temp_dir/unifs-cache`), and whether the password is required at launch (the stored key blob is deleted and the launch session is not restored). |
| `with_database_path`, `with_local_database` | Database file (or in-memory) and the local-profile schema flavor, which requires a `Local` provider. |
| `with_provider_factory`, `with_gdrive` | Injected factory, or GDrive credentials used to build one. |
| `with_clock`, `with_rng`, `with_files`, `with_browser`, `with_video_decoder`, `with_credstore` | Port injection. Unset ports fall back to the `System*` implementations and the platform keyring. |
| `with_bus_capacity(commands, queries, events)` | Channel sizes; `new` defaults to 64, 64 and 256 and `daemon` to 128, 128 and 512; zero is rejected. |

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

Parsing rules: unknown keys are ignored; a wrong TOML type or an out-of-range value becomes a `ConfigWarning` and the key is dropped; a `transport.backoff_base` greater than `transport.backoff_cap` drops both keys with `support.config.relation_violation`; an unreadable file yields a `config.read_failed` warning, a TOML parse failure `support.config.parse`, and a final validation failure falls back to `AppConfig::defaults`. Platform paths: the config file is `~/Library/Application Support/Unifs/config.toml` on macOS and `$XDG_CONFIG_HOME/unifs/config.toml` or `~/.config/unifs/config.toml` elsewhere; the data directory is `~/Library/Application Support/Unifs` on macOS and `$XDG_DATA_HOME/unifs` or `~/.local/share/unifs` elsewhere, falling back to a relative `unifs` path when no home is set.

Tunable constants in code:

| Constant | Value | Where |
| --- | --- | --- |
| `DEFAULT_COMMAND_CAPACITY`, `DEFAULT_QUERY_CAPACITY`, `DEFAULT_EVENT_CAPACITY` | 64, 64, 256 | `builder/mod.rs` |
| `MAX_OPERATIONS` | 512 | `ops.rs` |
| `PAGE_SIZE` | 1000 objects per provider page | `objects.rs` |
| `READ_CHUNK` | 8 MiB | `objects.rs` |
| `DOWNLOAD_CHUNK_MAX` | 16 MiB | `files/download.rs` |
| `MAX_ROTATION_CONVERGENCE` | 8 rounds | `vault_rotation/snapshot.rs` |
| Minimum poll wait | 50 ms | `sync_task.rs` |
| `LOCAL_AUTHORIZE_DELAY_DEFAULT_MS`, `LOCAL_AUTHORIZE_DELAY_MAX_MS` | 3000, 3,600,000 | `config_file.rs` |

```mermaid
flowchart LR
    FT["Cargo feature dev-local-provider"] --> BS["bootstrap: provider-local factory<br/>plus local database flavor"]
    TOML["config.toml"] --> P1["AppConfig keys"]
    TOML --> P2["gdrive.client_id / client_secret"]
    TOML --> P3["local.authorize_delay_ms"]
    P1 --> APP["UnifsAppBuilder"]
    P2 --> GD["GDriveFactory"]
    P3 --> PL["provider-local dev factory"]
    BO["builder options: with_config, with_database_path,<br/>with_bus_capacity, port injection"] --> APP
```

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

```mermaid
flowchart TD
    T["cargo nextest run -p app"] --> U["inline unit tests<br/>src/*/tests.rs"]
    T --> B["core_bus.rs and core_bus/*<br/>vault, files, journal, recovery, migration"]
    T --> BO["bootstrap_*: onboarding, removal,<br/>restart reconnect"]
    T --> OT["commit_verification, connect rollback and cancel,<br/>builder_edges, local_provider, log_gate"]
    H["tests/common harness<br/>ManualClock, fixed RNG, MemoryCredStore,<br/>in-memory files, provider-local"] --> B
    H --> BO
    H --> OT
```

## Gotchas

- **In-memory mode changes query behavior.** `QueryContext` exists only when `with_database_path(Some(path))` is used. With an in-memory database every query locks `CoreState` and waits behind the running command.
- **`QueryContext` is a snapshot.** Its vault id, session state and flag reasons are refreshed at build time and after every command that runs through the worker. Inline cancellations and replayed commands do not refresh it, so a query served from the context can briefly report the previous session state or miss a flag set by a cancellation.
- **The mutation set is fixed.** `UnlockVault`, `UnlockWithRecoveryKey`, `DownloadFile` and `CancelOperation` are not mutations: they emit no sync-state change and are not recorded as completed, so a retried request id after restart can run again. Every other command is treated as a mutation.
- **Long commands hold the lock per phase, not for the whole command.** The command worker and the sync task share the `CoreState` mutex, but upload and download release it around storage I/O and unlock/password/rotation flows release it around network phases. Queries and sync can interleave with a large transfer, though a flow that keeps the lock across provider calls still stalls both.
- **Replay beats execution.** Reusing a request id returns the cached terminal event even if the caller intended a new operation. The registry trims the oldest terminal entries down to 512; running entries are never evicted, so the map can exceed that cap.
- **Commit loops while other devices keep winning.** It retries after a lost revision race only when it makes progress; it returns `app.sync.rebase_conflict` when progress stops. Rotation convergence is different: it gives up after eight rounds with `app.sync.paused`.
- **Rotation resume depends on exact journal strings.** `rotation_step` maps seven fixed strings to steps and unknown values to 0. Adding or renaming a state requires updating that function, or a restart repeats the rotation from the beginning.
- **The File Key is never rotated.** Rotation replaces the Vault Key only; `file_keys()` is copied unchanged into the dual and single envelopes. An exposed File Key stays usable.
- **Recovery completeness is reported, not enforced.** Five copies are created and the reported count comes from listing and from the stored lookup list. Fewer copies still unlock.
- **Three variant codes are declared but unused.** `app.config.provider`, `app.vault.create_failed` and `app.recovery.set_incomplete` exist in `AppError` and its catalog test, but no flow in `src/` constructs them.
- **Mirror and compaction failures do not fail the command.** Maintenance runs after the command's terminal state is decided: a backup failure is logged at debug and sets `backup_behind` (readable through `UnifsApp::backup_behind`), and a compaction failure is logged at warn. Both leave the command successful.
- **Shutdown is best-effort.** `UnifsApp::shutdown` signals, aborts the service and sync tasks, and shuts the runtime down in the background without waiting for an in-flight command.
- **Most public recovery and maintenance helpers are not wired into the UI.** `unifsd` calls `recover_interrupted` once at startup; `resume_password_change`, `resume_rotation`, `rollback_recovery_replacement`, `scan_orphans` and `backup_behind` are exercised by `app` tests only.
- **Local database flavor requires a Local provider.** `with_local_database(true)` with a non-`Local` factory fails at build time with `app.provider.unsupported`; the reverse combination (a `Local` provider with the cloud database flavor) is not checked.
- **Duplicate account detection is Unicode case folding plus NFC.** `accounts::same_display_identifier` uses `types::casefold_nfc` on both identifiers.
- **The vault object limit is checked before appending.** `download_object` compares each 8 MiB read chunk against the remaining `vault.object_limit_bytes` budget before extending the buffer, and returns `app.vault.too_large` when it does not fit.

```mermaid
flowchart LR
    A["in-memory database"] --> A1["every query locks CoreState"]
    B["QueryContext snapshot"] --> B1["may briefly report stale session or miss a flag"]
    C["reused request id"] --> C1["cached terminal event, even for a new intent"]
    D["rotation resume uses exact strings"] --> D1["unknown state restarts rotation"]
    E["File Key never rotated"] --> E1["exposed File Key stays usable"]
    F["maintenance after terminal state"] --> F1["backup or compaction failure does not fail the command"]
```

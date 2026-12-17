# Vault lifecycle

## What it is

The vault lifecycle is the set of operations that create, open, repair and reshape a vault. It covers vault creation, unlock with a password, unlock with a recovery key, password change, recovery-set regeneration, rebuild from cloud objects, credential rebind after account changes, migration of a leaving account's parts, and moving the Master role to another account.

These operations change the object set or the local session. The metadata format itself is described in [Master Vault](master-vault.md).

```mermaid
flowchart LR
    C[create] --> U[unlock]
    U --> R[rebuild]
    R --> PC[password change]
    PC --> RR[recovery regeneration]
    RR --> ROT[Vault Key rotation]
    ROT --> MM[Master move]
    MM --> MIG[account migration]
```

## Why the project uses it

Unifs has no server that owns the vault. A device must find the Key Envelope in cloud storage, prove knowledge of a password or recovery key, and rebuild metadata from a snapshot and change records. Accounts can be reconnected with new credentials, removed, or promoted to Master, and the vault must survive that without losing metadata or file parts.

```mermaid
flowchart LR
    NOSERVER["no server owns the vault"] --> DEVICE["device must find the envelope"]
    DEVICE --> PROVE["prove password or recovery key"]
    PROVE --> REBUILD["rebuild metadata from snapshot and records"]
    ACCOUNTS["accounts reconnect, leave or promote"] --> REBUILD
```

Password change, recovery replacement, rotation and migration record progress in journals or in the vault. A crash can therefore leave enough information to finish or roll back the step, and a retry does not repeat destructive work blindly.

## How it works in Unifs

### Commands and entry points

| Command | Entry point | Terminal result |
| --- | --- | --- |
| `CreateVault` | `vault_flow::create` (`prepare_create_context`, `prepare_fresh_vault`, `publish_created`) | `VaultCreated` |
| `UnlockVault` | `vault_flow::unlock_prepare` → `unlock_discover` → `unlock_start` → `unlock_download` → `unlock_finish`; `vault_flow::unlock` wraps them | `VaultUnlocked` with `UnlockMethod::Password` |
| `UnlockWithRecoveryKey` | `vault_flow::unlock_with_recovery_prepare` → `unlock_with_recovery_publish` → `unlock_with_recovery_start` → `unlock_with_recovery_download` → `unlock_with_recovery_finish` | `VaultUnlocked` with `UnlockMethod::RecoveryKey` |
| `ChangePassword` | `vault_flow::change_password_start` → `change_password_publish` → `change_password_finish`, backed by `vault_recovery` | `PasswordChanged` |
| `RegenerateRecoveryKeys` | `vault_flow::regenerate_recovery` → `vault_recovery::regenerate_recovery` | `RecoveryKeysRegenerated` |
| `ConfirmRecoveryKeysSaved` | `vault_flow::confirm_recovery_keys` → `vault_recovery::confirm_recovery_keys` | `RecoveryKeysConfirmed` |
| `AcknowledgeRecoveryKeys` | `vault_flow::acknowledge_recovery_keys` | `RecoveryKeysAcknowledged` |
| `RotateVaultKey` | `vault_flow::rotate_search` → `rotate_discover` → `rotate_prepare` → `rotate_run` → `rotate_finish`, backed by `vault_rotation::rotate_inner` | `VaultKeyRotated` |
| `ConnectAccount` with `reconnect_account_id` | `accounts::connect_guard` → `accounts::authorize` → `accounts::connect_finish` | `AccountConnected` |
| `RemoveAccount` | `accounts::remove_account` dispatches to `master_move::remove_master`, `migration::remove_secondary`, or `accounts::finish_removal` | `AccountRemoved` |

A Vault Key rotation is a lifecycle operation, but its phases and key rules are on [Vault Key rotation and password change](vault-key-rotation.md). This page covers only its place among the other operations.

```mermaid
flowchart LR
    CMD["Command"] --> FLOW{"which flow?"}
    FLOW -- "CreateVault" --> CREATE["vault_flow::create"]
    FLOW -- "UnlockVault, UnlockWithRecoveryKey" --> UNLOCK["vault_flow::unlock family"]
    FLOW -- "ChangePassword, recovery commands" --> REC["vault_flow and vault_recovery"]
    FLOW -- "RotateVaultKey" --> ROT["vault_flow and vault_rotation"]
    FLOW -- "ConnectAccount" --> CONN["accounts::connect"]
    FLOW -- "RemoveAccount" --> REM["master_move, migration or finish_removal"]
    CREATE --> RESULT["one CommandResult"]
    UNLOCK --> RESULT
    REC --> RESULT
    ROT --> RESULT
    CONN --> RESULT
    REM --> RESULT
```

### Lock phases

The command worker runs one command at a time, but the long lifecycle flows do not hold the `CoreState` lock across provider I/O. Unlock, recovery unlock, password change, rotation, Master move and secondary migration are split into a short locked prepare, unlocked provider work, and a short locked finish.

```mermaid
flowchart LR
    A["command worker"] --> B["locked prepare: session, keys, journal, start value"]
    B --> C["unlocked provider work: authorize, list, download, upload"]
    C --> D["locked finish: re-check, vault commit, projection, journal"]
    D --> E{"envelope revision or key version changed?"}
    E -- yes --> F["discard the upload, app.envelope.conflict"]
    E -- no --> G["CommandResult"]
```

A flow that publishes an envelope re-checks the session's envelope revision and key version before it commits. A change made while it was unlocked means another writer moved the envelope, so the uploaded object is discarded and the command fails with `app.envelope.conflict`. In-progress flags (`rebuild_in_progress`, `rotation_in_progress`, `master_move_in_progress`, `migration_in_progress`) keep the sync poll out of the vault work between the phases.

### Storage locations

A provider account has three folders under one root:

| Location | Google Drive path | Content |
| --- | --- | --- |
| `LocationKind::Vault` | `Unifs/Vault` | Key Envelope, snapshots, change records |
| `LocationKind::Recovery` | `Unifs/Recovery` | Recovery copies |
| `LocationKind::Data` | `Unifs/Data` | File parts |

`ensure_location` creates the root folder and the kind folder when they are missing and returns the folder id. The default names are `Unifs`, `Vault`, `Recovery` and `Data`, defined in `crates/provider-gdrive/src/config.rs`.

```mermaid
flowchart TB
    ROOT["Unifs"] --> V["Vault: envelope, snapshots, change records"]
    ROOT --> R["Recovery: recovery copies"]
    ROOT --> D["Data: file parts"]
```

### Create

`vault_flow::create` runs these steps:

1. `prepare_create_context` refuses when a session exists or the database already stores a vault id, with `app.vault.exists`. It requires at least one pending or connected account, otherwise `app.account.none_connected`.
2. The Master account is the first account in `pending_order` that is still pending. If none, it is the first pending account, then the first connected account. The second entry in the ordered account list becomes `Backup` unless it is the Master; the rest become `Secondary`.
3. Both the Vault and Recovery locations must be empty, otherwise `app.vault.exists`.
4. `RebindSession` prepares the pending accounts and moves their credentials from the bootstrap vault namespace to the new vault id.
5. Two keys are generated at version 1: the Vault Key and the File Key. The Key Envelope is sealed at envelope revision 1 under the password with the configured Argon2id policy.
6. Five recovery keys are generated. Each produces one recovery copy, named by its 32-hex lookup.
7. The root node is created with the nil UUID and the name `Unifs`. A snapshot is built at vault revision 0 with format version 1, `vault_key_version` 1, the account records, the root, no parts and an empty pending list.
8. The device-local recovery marker is set to not acknowledged before the first upload.
9. The envelope, the five recovery copies and the snapshot are uploaded in that order. Any failure deletes the uploaded objects and rolls the credential rebind back.
10. The database is initialized with the snapshot and the recovery lookups, the session is installed, and `VaultUnlocked`, `RecoveryStatusChanged` and `SyncStateChanged` are emitted. The Backup mirror is scheduled with `backup_due` and runs as maintenance after the command.

The result carries all five recovery keys once. The local database stores no copy of them.

```mermaid
sequenceDiagram
    participant A as app
    participant P as provider
    participant L as local db
    A->>A: prepare context: master, roles, empty locations
    A->>A: rebind pending credentials
    A->>A: generate Vault Key, File Key, 5 recovery keys
    A->>P: upload envelope revision 1
    A->>P: upload 5 recovery copies
    A->>P: upload snapshot revision 0
    A->>L: initialize with snapshot and recovery lookups
    A->>A: install session, schedule the backup mirror
```

### Unlock with a password

1. `discover_envelope` chooses candidate accounts. If a vault id is known, it uses only the Master account. Otherwise it uses every pending and connected account, sorted and deduplicated by id.
2. For each candidate, it ensures the Vault and Recovery locations, lists objects, and keeps those named `envelope-<revision>`.
3. Envelopes are tried from the highest envelope revision down. Within one revision, the earliest provider creation time and then the smallest provider object id decide the order.
4. `open_envelope` derives the key with Argon2id and decrypts the key lists. A failed authentication means the password does not open that envelope; the next envelope is tried. Other crypto errors stop the flow.
5. If at least one envelope existed but none opened, the result is `app.vault.invalid_password`. If no envelope existed and no account access failed, the result is `app.vault.not_found`.
6. The opened keys and envelope revision are carried in an `UnlockStart`: `unlock_start` finds the newest decodable snapshot and starts the credential rebind, `unlock_download` collects the winning records, and `unlock_finish` rebuilds the projection and publishes the session.

```mermaid
flowchart TD
    A["unlock request"] --> B{"vault id known?"}
    B -- yes --> C["Master account only"]
    B -- no --> D["every pending and connected account"]
    C --> E["list envelopes, highest revision first"]
    D --> E
    E --> F{"open_envelope with the password?"}
    F -- "AEAD failure" --> E
    F -- "other crypto error" --> X["stop with that error"]
    F -- opened --> G["UnlockStart with the envelope revision"]
    E --> H{"saw an envelope?"}
    H -- yes --> I["app.vault.invalid_password"]
    H -- no --> J["app.vault.not_found or the last account error"]
```

### Unlock with a recovery key

1. The recovery key is parsed and its lookup is derived. The lookup is the object name of the copy.
2. Candidate accounts are the Master account when the vault id is known, otherwise every pending and connected account.
3. The copy is downloaded and opened with the recovery key. The recovered keys must include a key for the newest snapshot's key version and decrypt a snapshot, otherwise `app.recovery.copy_stale`.
4. A new envelope is sealed at `current envelope revision + 1` under the new password with the same key lists, published, and checked for an envelope race.
5. Five new recovery keys are generated, journaled with the previous lookups, and their copies are uploaded.
6. The vault is rebuilt from cloud objects, older envelopes are deleted, and the new recovery keys are returned once.

The command requires a new password. It does not open the vault without replacing the password.

```mermaid
flowchart TD
    A["recovery key"] --> B["derive lookup = copy object name"]
    B --> C["candidates: Master if the vault id is known, else every account"]
    C --> D["download and open the copy"]
    D --> E{"keys open the newest snapshot?"}
    E -- no --> F["app.recovery.copy_stale"]
    E -- yes --> G["seal a new envelope at revision + 1 under the new password, publish, check the race"]
    G --> H["generate 5 new recovery keys, journal the lookups, upload the copies"]
    H --> I["rebuild from cloud, delete older envelopes, return the keys once"]
```

### Password change

1. The command requires an unlocked session.
2. The newest envelope is opened with the current password. A failed authentication returns `app.vault.invalid_password` before any write.
3. A password-change journal records `started`.
4. Up to three attempts are made. Each attempt re-reads the newest envelope, seals the same key lists under the new password at the next envelope revision, and publishes it under the expected object name.
5. An `app.envelope.conflict` means another writer published at that revision; the attempt is retried.
6. On success, every other envelope is deleted, the session envelope revision and the stored keyring are updated, sync state is refreshed, and the journal records `done`.

The Vault Key and File Key do not change. Only the envelope wrap changes, so vault objects are not re-encrypted.

```mermaid
flowchart TD
    A["unlocked session required"] --> B["open the newest envelope with the current password"]
    B --> C["journal started"]
    C --> D["attempt up to 3: re-read, seal the same keys at the next revision, publish"]
    D --> E{"publish won?"}
    E -- no --> D
    E -- yes --> F["delete older envelopes"]
    F --> G["update session revision and keyring, refresh sync state"]
    G --> H["journal done"]
```

### Recovery-set regeneration

1. The command requires an unlocked session and refuses while another recovery replacement journal is pending, with `app.operation.in_progress`.
2. The current envelope is opened with the password.
3. Five new recovery keys and their lookups are generated. The journal records the new and previous lookups.
4. The five new copies are uploaded. The journal stops at `new_copies_uploaded` and the new keys are returned once.
5. The old copies are not deleted yet. They stay usable until the user confirms.
6. `ConfirmRecoveryKeysSaved` requires the journal at `new_copies_uploaded`. It checks that every new copy exists (`app.recovery.copy_missing`), deletes the previous copies, replaces the stored lookup list, records `user_confirmed`, `old_copies_deleted` and `done`, marks the set acknowledged, and emits the recovery status.

`AcknowledgeRecoveryKeys` only marks the set acknowledged. It does not change keys or copies.

```mermaid
flowchart TD
    A["regenerate with the password"] --> B["journal generated with new and previous lookups"]
    B --> C["upload 5 new copies"]
    C --> D["journal new_copies_uploaded, return the keys once"]
    D --> E["user confirms"]
    E --> F["check that every new copy exists"]
    F --> G["delete previous copies, replace the lookup list"]
    G --> H["journal user_confirmed, old_copies_deleted, done, acknowledge the set"]
```

### Rebuild from cloud objects

The rebuild helpers live in `crates/app/src/vault_rebuild.rs` and are used by password unlock, recovery unlock and polling.

1. `find_bootstrap_snapshot` lists snapshots from the highest revision down. For each, it reads the container header, takes the key version and binding id, skips the snapshot when the keyring has no key for that version, and tries to decode it. The first snapshot that decodes becomes the base.
2. The vault id comes from the snapshot, or from the container binding when the vault id is not yet known. The Master account is identified from the provider that holds the store.
3. `begin_rebuild` restores deferred accounts, starts a `RebindSession` restricted to the snapshot accounts, commits it, captures its key state and sets the known vault id.
4. `download_rebuild` lists change records and walks from `snapshot revision + 1` to the highest change-record revision. At each revision it selects the winner, downloads it and decodes it with the key version from its header. A missing winner, a missing key or a decode failure stops the walk and sets `truncated`. `vault::replay` then applies the collected records in order.
5. `prepare_rebuild` builds the session and the applied log from the replayed state and winner names, finalizes the account rebinds, saves the keys, writes sync state, replaces the database projection in one transaction and writes returned thumbnails to the cache.
6. `publish_rebuilt` installs the session and applied log, finishes the rebind, schedules the Backup mirror, and emits `VaultUnlocked`, `RecoveryStatusChanged` and `SyncStateChanged`. A truncated replay still unlocks, but emits `SyncState::Conflict`.

The diagram shows the rebuild decision path from an unlock request to a published session.

```mermaid
flowchart TD
    A["Unlock request"] --> B{"Vault id known?"}
    B -- "yes" --> C["List envelopes on the Master account"]
    B -- "no" --> D["List envelopes on every pending and connected account"]
    C --> E["Try envelopes from highest revision down"]
    D --> E
    E -- "password opens one" --> F["Find the newest snapshot that decrypts"]
    E -- "none opens" --> X["app.vault.invalid_password, app.vault.not_found or a provider error"]
    F --> G["Replay winning records from snapshot + 1"]
    G --> H{"Gap, missing key or decode failure?"}
    H -- "no" --> I["Replace the local projection, unlock"]
    H -- "yes" --> J["Replace a partial projection, unlock with SyncState::Conflict"]
```

Polling calls the same rebuild when a late winner appears at an already applied revision, or when a snapshot revision is ahead of the applied revision. The second case emits `SyncState::Conflict`.

### Credential rebind after account changes

OAuth credentials are stored per vault and account: `CredentialSlot::oauth_account(vault_id, account_id)`. Before a vault exists, accounts use a bootstrap vault id instead.

`RebindSession` moves pending accounts into the vault namespace:

1. `begin` reads each pending account's bootstrap credential and restores a provider with a credential-update sink. A missing or unrestorable Master credential fails the flow. A missing or unrestorable secondary is skipped with a warning.
2. `commit` copies each bootstrap credential to the vault-scoped slot.
3. `finish` installs the prepared account runtimes, deletes the bootstrap slots, and clears the bootstrap vault id when no pending account, deferred account or bootstrap credential remains.
4. `rollback` restores the previous target credentials and key state.

```mermaid
flowchart LR
    BOOT["bootstrap vault credential slot"] --> BEGIN["RebindSession::begin"]
    BEGIN --> COMMIT["commit: copy to the vault-scoped slot"]
    COMMIT --> FINISH["finish: install runtimes, delete bootstrap slots"]
    BEGIN --> SKIP["unrestorable secondary skipped with a warning"]
    COMMIT --> ROLLBACK["rollback: restore target credentials and key state"]
```

A connect runs as `accounts::connect_guard` (locked checks), `accounts::authorize` (provider consent without the lock), and `accounts::connect_finish` (locked commit). `connect_guard` rejects a provider that does not match the factory and, while the vault is locked, requires a reconnect of an account that is still active. With `reconnect_account_id` set, `connect_finish` calls the internal `reconnect` path. It is allowed when the account is `Disconnected`, when its provider cannot be restored, or when the vault is locked. It rejects a duplicate display identifier, stores the new credential in the vault-scoped slot, deletes a stale bootstrap slot, and restores the provider. When a session is open, it commits `AccountUpdated` if the account is in the vault or `AccountAdded` if it is not. On failure it restores the credential, provider, locations, pending entry and deferred entry.

### Account migration

`RemoveAccount` routes by role and by part ownership:

| Condition | Path |
| --- | --- |
| No local vault | remove the bootstrap account |
| Account is `Master` | `master_move::remove_master` |
| Account holds parts | `migration::remove_secondary` |
| Otherwise | `accounts::finish_removal` |

`remove_secondary` runs one migration at a time and refuses while another migration journal is pending.

1. It collects every part stored on the leaving account.
2. `plan_migration` places replacement parts on the remaining accounts.
3. It reserves the required bytes per destination and writes a relocation journal.
4. It streams each source part, verifies provider metadata, length and the recorded app hash, and splits the bytes into destination segments.
5. Each new part is uploaded and produces a `PartRecord` with the new provider id, cloud object name, provider checksum and app hash.
6. It commits one `PartsSet` per affected file. Only then does it delete the old objects, release reservations and finish the journal.
7. On failure it deletes the copied segments, applies `Rollback`, releases reservations and leaves the account in place.

```mermaid
flowchart TD
    A["RemoveAccount"] --> B{"role or parts?"}
    B -- Master --> M["master_move::remove_master"]
    B -- "holds parts" --> G["migration::remove_secondary"]
    B -- "otherwise" --> F["accounts::finish_removal"]
    G --> H["plan_migration, reserve, write journal"]
    H --> I["copy, verify, upload new parts"]
    I --> J["commit PartsSet per file"]
    J --> K["delete old objects, release, finish journal"]
```

### Master move

`remove_master` moves the Master role before the old account is removed.

1. It requires the source account to have role `Master` and refuses while another master-move journal is pending.
2. The target is the active account with the smallest id among the other accounts that have a provider. If none exists, it returns `app.account.master_move_unavailable`.
3. It journals `started:<target>` and copies every vault and recovery object to the target. An existing object of the same size is skipped; size and any provider checksum are checked after upload.
4. It commits one record with two `AccountUpdated` operations: the source becomes `Secondary` and the target becomes `Master`.
5. It copies again, deletes all vault and recovery objects from the old Master, removes the account and its credentials, and journals `done`.

```mermaid
flowchart TD
    A["remove_master"] --> B["source must be Master and hold no parts"]
    B --> C["target: smallest active account id with a provider"]
    C --> D["journal started:target"]
    D --> E["copy vault and recovery objects"]
    E --> F["commit AccountUpdated twice: source Secondary, target Master"]
    F --> G["copy again, delete source objects, remove the account"]
    G --> H["journal done"]
```

## Where it lives in the code

| Concern | Path | Crate |
| --- | --- | --- |
| Create, unlock and dispatch | `crates/app/src/vault_create/`, `crates/app/src/vault_flow.rs` | [app](../crates/app.md) |
| Password change, recovery regeneration, recovery unlock | `crates/app/src/vault_recovery/` | [app](../crates/app.md) |
| Rebuild and envelope discovery | `crates/app/src/vault_rebuild.rs` | [app](../crates/app.md) |
| Vault Key rotation | `crates/app/src/vault_rotation/` | [app](../crates/app.md) |
| Credential rebind | `crates/app/src/vault_rebind/` | [app](../crates/app.md) |
| Master move | `crates/app/src/master_move.rs` | [app](../crates/app.md) |
| Secondary migration | `crates/app/src/migration/` | [app](../crates/app.md) |
| Commit and object access | `crates/app/src/commit.rs`, `crates/app/src/objects.rs` | [app](../crates/app.md) |
| Backup mirror | `crates/app/src/backup.rs` | [app](../crates/app.md) |
| Interrupted-operation recovery | `crates/app/src/recovery/` | [app](../crates/app.md) |
| Projection rebuild | `crates/db/src/rebuild.rs`, `crates/db/src/database/reservations.rs` | [db](../crates/db.md) |
| Envelope selection and polling | `crates/sync/src/envelope.rs`, `crates/sync/src/polling.rs` | [sync](../crates/sync.md) |
| Envelope and recovery-copy formats | `crates/crypto/src/envelope.rs`, `crates/crypto/src/recovery_copy.rs`, `crates/crypto/src/key_schedule.rs` | [crypto](../crates/crypto.md) |
| Storage folders | `crates/provider-gdrive/src/provider/mod.rs`, `crates/provider-gdrive/src/config.rs` | [provider-gdrive](../crates/provider-gdrive.md) |
| Migration planning and journal states | `crates/storage/src/` | [storage](../crates/storage.md) |

Key API items:

| Item | Rustdoc |
| --- | --- |
| `AppError` | [enum.AppError.html](../api/app/enum.AppError.html) |
| `CommandResult`, `UnlockMethod` | [enum.CommandResult.html](../api/protocol/enum.CommandResult.html), [enum.UnlockMethod.html](../api/protocol/enum.UnlockMethod.html) |
| `seal_envelope`, `open_envelope` | [fn.seal_envelope.html](../api/crypto/fn.seal_envelope.html), [fn.open_envelope.html](../api/crypto/fn.open_envelope.html) |
| `seal_recovery_copy`, `open_recovery_copy`, `derive_recovery_lookup` | [fn.seal_recovery_copy.html](../api/crypto/fn.seal_recovery_copy.html), [fn.open_recovery_copy.html](../api/crypto/fn.open_recovery_copy.html), [fn.derive_recovery_lookup.html](../api/crypto/fn.derive_recovery_lookup.html) |
| `plan_poll`, `RebuildReason` | [fn.plan_poll.html](../api/sync/fn.plan_poll.html), [enum.RebuildReason.html](../api/sync/enum.RebuildReason.html) |
| `RebuildOutcome` | [struct.RebuildOutcome.html](../api/db/struct.RebuildOutcome.html) |
| `replay` | [fn.replay.html](../api/vault/fn.replay.html) |

The key model is described in [key hierarchy](key-hierarchy.md) and [recovery keys](recovery-keys.md). Journal states and resume rules are described in [operation journals](operation-journals.md).

```mermaid
flowchart TB
    subgraph APP["app"]
        FLOW["vault_flow, vault_create"]
        RECOVERY["vault_recovery"]
        REBUILD["vault_rebuild"]
        ROTATION["vault_rotation"]
        REBIND["vault_rebind"]
        MOVE["master_move and migration"]
    end
    subgraph SUPPORT["supporting crates"]
        DB["db: rebuild and reservations"]
        SYNC["sync: envelope and polling"]
        CRYPTO["crypto: envelope, recovery copy, key schedule"]
        GDRIVE["provider-gdrive: folders"]
        STORAGE["storage: migration planning and journals"]
    end
    FLOW --> CRYPTO
    RECOVERY --> CRYPTO
    REBUILD --> DB
    REBUILD --> SYNC
    ROTATION --> CRYPTO
    REBIND --> GDRIVE
    MOVE --> STORAGE
    MOVE --> DB
```

## Rules and invariants

- One command runs at a time on the command worker. Lifecycle flows never overlap inside one process; the long flows release the `CoreState` lock around provider I/O, and sync stands down while a rebuild, rotation, Master move or migration is in progress.
- Create requires no local vault and both cloud locations empty. A leftover object blocks creation.
- Every vault state has exactly one account with role `Master`. A `Backup` account is optional.
- The Master account is chosen at creation by order, not by the user. The first eligible pending account wins.
- A password unlock does not change the Master Vault objects. It reads the envelope, a snapshot and records, then may refresh the Backup mirror.
- A password change replaces the envelope wrap at the next envelope revision and deletes older envelopes. Vault objects remain encrypted under the same Vault Key.
- A recovery-key unlock replaces the password and generates a new recovery set that must be confirmed. The same Vault Key and File Keys are reused.
- Recovery regeneration uploads all new copies before deleting any old copy, and deletes old copies only after `ConfirmRecoveryKeysSaved`.
- A rebuild applies records contiguously from `snapshot revision + 1`. It never skips a missing revision.
- The local projection is replaced in one database transaction. A failed rebuild leaves the previous projection intact.
- A credential is copied to the vault-scoped slot during the rebind commit. The bootstrap slot is deleted only after the vault exists and the rebind finishes.
- A migration commits the new `PartsSet` before deleting any old part. A failure deletes only the new segments.
- A Master move commits the role swap before deleting the old Master's objects. The old account is removed only after the copy succeeds twice.
- Password change, recovery replacement and migration write their journal entry before the upload or copy they guard. Rotation commits its pending operation into the vault before it writes the key journal entry. Resume reads the journal, not an in-memory step counter.
- Recovery keys are returned once in a command result. They are never put on the global event broadcast or in logs.

```mermaid
flowchart TD
    IN["vault invariants"] --> ROLES["one Master; roles swap before the old account is removed"]
    IN --> ORDER["commit before delete: PartsSet, role swap, recovery copies"]
    IN --> CONTIG["rebuild applies contiguous records; projection replaced in one transaction"]
    IN --> DURABLE["journal before guarded work; resume reads the journal"]
    IN --> ONCE["recovery keys returned once, never broadcast"]
```

## Limitations and trade-offs

- The Master account is the only place unlock looks for envelopes when a vault id is known. Losing access to it blocks unlock even when the Backup account holds a mirror.
- Create requires both the Vault and Recovery folders to be empty. An object left by a failed cleanup blocks a new vault until it is removed.
- Recovery replacement is two-phase. Until the user confirms, the old recovery keys remain usable and both old and new copies may exist. A failed upload can leave partial new copies behind.
- A recovery-key unlock replaces the password and the recovery set. It cannot open the vault without setting a new password.
- A rebuild stops at the first missing or undecodable record. It unlocks with the state it has and reports `SyncState::Conflict`; it does not fetch the missing record from another source.
- Polling rebuilds on a late winner or a snapshot ahead of the applied revision. It does not repair an arbitrary gap while a session is active.
- Compaction can delete records that an offline device still needs. That device must rebuild from the newest snapshot.
- Master move is a single flow with a journal. A pending Master-move journal is abandoned, not resumed, by the startup recovery pass: it is marked failed and its reservations are released. Until a host runs that pass, a retry is refused with `app.operation.in_progress`.
- Account migration runs one account at a time and one migration journal at a time. A large account can hold the command worker for the whole transfer.
- Password change makes up to three attempts and returns `app.envelope.conflict` if none wins. A busy writer can therefore block a password change.
- Vault Key rotation converges for at most eight rounds and then returns `app.sync.paused`.
- The unlock commands require provider access. A launch with a stored key blob can restore the session from the local projection, but any rebuild needs the cloud.
- A secondary account whose credential cannot be restored is skipped during create or rebuild. Creation still succeeds, but that account stays unavailable until it is reconnected.
- Master move picks the smallest active account id, not a user choice. The role swap makes the old Master `Secondary` and the target `Master`; the old account is then removed. No new `Backup` is assigned by the move.
- Five recovery copies protect keys, not metadata or file content. They do not make the vault or files redundant across accounts.

```mermaid
flowchart LR
    subgraph SINGLE["single points"]
        M["Master account is the only unlock source when the vault id is known"]
        C["create needs both cloud folders empty"]
    end
    subgraph PARTIAL["partial operations"]
        P1["recovery replacement is two-phase: old and new copies coexist"]
        P2["rebuild stops at the first gap and unlocks truncated"]
        P3["Master move is abandoned, not resumed, by the startup pass"]
        P4["migration holds the command worker for the whole transfer"]
    end
    SINGLE --> COST["availability and completion trade-offs"]
    PARTIAL --> COST
```

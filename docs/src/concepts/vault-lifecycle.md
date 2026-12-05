# Vault lifecycle

## What it is

The vault lifecycle is the set of operations that create, open, repair and reshape a vault. It covers vault creation, unlock with a password, unlock with a recovery key, password change, recovery-set regeneration, rebuild from cloud objects, credential rebind after account changes, migration of a leaving account's parts, and moving the Master role to another account.

These operations change the object set or the local session. The metadata format itself is described in [Master Vault](master-vault.md).

## Why the project uses it

Unifs has no server that owns the vault. A device must find the Key Envelope in cloud storage, prove knowledge of a password or recovery key, and rebuild metadata from a snapshot and change records. Accounts can be reconnected with new credentials, removed, or promoted to Master, and the vault must survive that without losing metadata or file parts.

Password change, recovery replacement, rotation and migration record progress in journals or in the vault. A crash can therefore leave enough information to finish or roll back the step, and a retry does not repeat destructive work blindly.

## How it works in Unifs

### Commands and entry points

| Command | Entry point | Terminal result |
| --- | --- | --- |
| `CreateVault` | `vault_flow::create` | `VaultCreated` |
| `UnlockVault` | `vault_flow::unlock` | `VaultUnlocked` with `UnlockMethod::Password` |
| `UnlockWithRecoveryKey` | `vault_flow::unlock_with_recovery` | `VaultUnlocked` with `UnlockMethod::RecoveryKey` |
| `ChangePassword` | `vault_recovery::change_password` | `PasswordChanged` |
| `RegenerateRecoveryKeys` | `vault_recovery::regenerate_recovery` | `RecoveryKeysRegenerated` |
| `ConfirmRecoveryKeysSaved` | `vault_recovery::confirm_recovery_keys` | `RecoveryKeysConfirmed` |
| `AcknowledgeRecoveryKeys` | `vault_flow::acknowledge_recovery_keys` | `RecoveryKeysAcknowledged` |
| `RotateVaultKey` | `vault_rotation::rotate_inner` | `VaultKeyRotated` |
| `ConnectAccount` with `reconnect_account_id` | `accounts::connect` | `AccountConnected` |
| `RemoveAccount` | `master_move::remove_master`, `migration::remove_secondary`, or `accounts::finish_removal` | `AccountRemoved` |

A Vault Key rotation is a lifecycle operation, but its phases and key rules are on [Vault Key rotation and password change](vault-key-rotation.md). This page covers only its place among the other operations.

### Storage locations

A provider account has three folders under one root:

| Location | Google Drive path | Content |
| --- | --- | --- |
| `LocationKind::Vault` | `Unifs/Vault` | Key Envelope, snapshots, change records |
| `LocationKind::Recovery` | `Unifs/Recovery` | Recovery copies |
| `LocationKind::Data` | `Unifs/Data` | File parts |

`ensure_location` creates the root folder and the kind folder when they are missing and returns the folder id. The default names are `Unifs`, `Vault`, `Recovery` and `Data`, defined in `crates/provider-gdrive/src/config.rs`.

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
10. The database is initialized with the snapshot and the recovery lookups, the session is installed, the Backup account is mirrored, and `VaultUnlocked`, `RecoveryStatusChanged` and `SyncStateChanged` are emitted.

The result carries all five recovery keys once. The local database stores no copy of them.

### Unlock with a password

1. `discover_envelope` chooses candidate accounts. If a vault id is known, it uses only the Master account. Otherwise it uses every pending and connected account, sorted and deduplicated by id.
2. For each candidate, it ensures the Vault and Recovery locations, lists objects, and keeps those named `envelope-<revision>`.
3. Envelopes are tried from the highest envelope revision down. Within one revision, the earliest provider creation time and then the smallest provider object id decide the order.
4. `open_envelope` derives the key with Argon2id and decrypts the key lists. A failed authentication means the password does not open that envelope; the next envelope is tried. Other crypto errors stop the flow.
5. If at least one envelope existed but none opened, the result is `app.vault.invalid_password`. If no envelope existed and no account access failed, the result is `app.vault.not_found`.
6. The opened keys are passed to `rebuild_from_cloud` with the envelope revision.

### Unlock with a recovery key

1. The recovery key is parsed and its lookup is derived. The lookup is the object name of the copy.
2. Candidate accounts are the Master account when the vault id is known, otherwise every pending and connected account.
3. The copy is downloaded and opened with the recovery key. The recovered keys must include a key for the newest snapshot's key version and decrypt a snapshot, otherwise `app.recovery.copy_stale`.
4. A new envelope is sealed at `current envelope revision + 1` under the new password with the same key lists, published, and checked for an envelope race.
5. Five new recovery keys are generated, journaled with the previous lookups, and their copies are uploaded.
6. The vault is rebuilt from cloud objects, older envelopes are deleted, and the new recovery keys are returned once.

The command requires a new password. It does not open the vault without replacing the password.

### Password change

1. The command requires an unlocked session.
2. The newest envelope is opened with the current password. A failed authentication returns `app.vault.invalid_password` before any write.
3. A password-change journal records `started`.
4. Up to three attempts are made. Each attempt re-reads the newest envelope, seals the same key lists under the new password at the next envelope revision, and publishes it under the expected object name.
5. An `app.envelope.conflict` means another writer published at that revision; the attempt is retried.
6. On success, every other envelope is deleted, the session envelope revision and the stored keyring are updated, sync state is refreshed, and the journal records `done`.

The Vault Key and File Key do not change. Only the envelope wrap changes, so vault objects are not re-encrypted.

### Recovery-set regeneration

1. The command requires an unlocked session and refuses while another recovery replacement journal is pending, with `app.operation.in_progress`.
2. The current envelope is opened with the password.
3. Five new recovery keys and their lookups are generated. The journal records the new and previous lookups.
4. The five new copies are uploaded. The journal stops at `new_copies_uploaded` and the new keys are returned once.
5. The old copies are not deleted yet. They stay usable until the user confirms.
6. `ConfirmRecoveryKeysSaved` requires the journal at `new_copies_uploaded`. It checks that every new copy exists (`app.recovery.copy_missing`), deletes the previous copies, replaces the stored lookup list, records `user_confirmed`, `old_copies_deleted` and `done`, marks the set acknowledged, and emits the recovery status.

`AcknowledgeRecoveryKeys` only marks the set acknowledged. It does not change keys or copies.

### Rebuild from cloud objects

`vault_flow::rebuild_from_cloud` is used by password unlock, recovery unlock, and polling.

1. `find_bootstrap_snapshot` lists snapshots from the highest revision down. For each, it reads the container header, takes the key version and binding id, skips the snapshot when the keyring has no key for that version, and tries to decode it. The first snapshot that decodes becomes the base.
2. The vault id comes from the snapshot, or from the container binding when the vault id is not yet known. The Master account is identified from the provider that holds the store.
3. `RebindSession` is started, restricted to the snapshot accounts, committed, and its key state captured.
4. `prepare_rebuild` starts at `snapshot revision + 1` and walks up to the highest change-record revision. At each revision the winner is selected, downloaded and decoded with the key version from its header. A missing winner, a missing key or a decode failure stops the walk and sets `truncated`.
5. `vault::replay` applies the collected records in order. The resulting state, its revision and the winning record names form the session and applied log.
6. The database projection is replaced in one transaction. Returned thumbnails are written to the cache.
7. `publish_rebuilt` installs the session, finishes the rebind, mirrors to Backup and emits `VaultUnlocked`, `RecoveryStatusChanged` and `SyncStateChanged`. A truncated replay still unlocks, but emits `SyncState::Conflict`.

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
    H -- "no" --> I["Replace the local projection; unlock"]
    H -- "yes" --> J["Replace a partial projection; unlock with SyncState::Conflict"]
```

Polling calls the same rebuild when a late winner appears at an already applied revision, or when a snapshot revision is ahead of the applied revision. The second case emits `SyncState::Conflict`.

### Credential rebind after account changes

OAuth credentials are stored per vault and account: `CredentialSlot::oauth_account(vault_id, account_id)`. Before a vault exists, accounts use a bootstrap vault id instead.

`RebindSession` moves pending accounts into the vault namespace:

1. `begin` reads each pending account's bootstrap credential and restores a provider with a credential-update sink. A missing or unrestorable Master credential fails the flow. A missing or unrestorable secondary is skipped with a warning.
2. `commit` copies each bootstrap credential to the vault-scoped slot.
3. `finish` installs the prepared account runtimes, deletes the bootstrap slots, and clears the bootstrap vault id when no pending account, deferred account or bootstrap credential remains.
4. `rollback` restores the previous target credentials and key state.

`accounts::reconnect` handles a changed credential for an existing account. It is allowed when the account is `Disconnected`, when its provider cannot be restored, or when the vault is locked. It authorizes again, rejects a duplicate display identifier, stores the new credential in the vault-scoped slot, deletes a stale bootstrap slot, and restores the provider. When a session is open, it commits `AccountUpdated` if the account is in the vault or `AccountAdded` if it is not. On failure it restores the credential, provider, locations, pending entry and deferred entry.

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

### Master move

`remove_master` moves the Master role before the old account is removed.

1. It requires the source account to have role `Master` and refuses while another master-move journal is pending.
2. The target is the active account with the smallest id among the other accounts that have a provider. If none exists, it returns `app.account.master_move_unavailable`.
3. It journals `started:<target>` and copies every vault and recovery object to the target. An existing object of the same size is skipped; size and any provider checksum are checked after upload.
4. It commits one record with two `AccountUpdated` operations: the source becomes `Secondary` and the target becomes `Master`.
5. It copies again, deletes all vault and recovery objects from the old Master, removes the account and its credentials, and journals `done`.

## Where it lives in the code

| Concern | Path | Crate |
| --- | --- | --- |
| Create, unlock and dispatch | `crates/app/src/vault_create.rs`, `crates/app/src/vault_flow.rs` | [app](../crates/app.md) |
| Password change, recovery regeneration, recovery unlock | `crates/app/src/vault_recovery.rs` | [app](../crates/app.md) |
| Rebuild and envelope discovery | `crates/app/src/vault_rebuild.rs` | [app](../crates/app.md) |
| Vault Key rotation | `crates/app/src/vault_rotation.rs` | [app](../crates/app.md) |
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

## Rules and invariants

- One command runs at a time on the command worker. Lifecycle flows never overlap inside one process.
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

## Limitations and trade-offs

- The Master account is the only place unlock looks for envelopes when a vault id is known. Losing access to it blocks unlock even when the Backup account holds a mirror.
- Create requires both the Vault and Recovery folders to be empty. An object left by a failed cleanup blocks a new vault until it is removed.
- Recovery replacement is two-phase. Until the user confirms, the old recovery keys remain usable and both old and new copies may exist. A failed upload can leave partial new copies behind.
- A recovery-key unlock replaces the password and the recovery set. It cannot open the vault without setting a new password.
- A rebuild stops at the first missing or undecodable record. It unlocks with the state it has and reports `SyncState::Conflict`; it does not fetch the missing record from another source.
- Polling rebuilds on a late winner or a snapshot ahead of the applied revision. It does not repair an arbitrary gap while a session is active.
- Compaction can delete records that an offline device still needs. That device must rebuild from the newest snapshot.
- Master move is a single flow with a journal, but interrupted-operation recovery handles only upload, delete and relocation journals. A crash after the Master-move journal starts leaves the journal pending, and a retry is refused with `app.operation.in_progress`.
- Account migration runs one account at a time and one migration journal at a time. A large account can hold the command worker for the whole transfer.
- Password change makes up to three attempts and returns `app.envelope.conflict` if none wins. A busy writer can therefore block a password change.
- Vault Key rotation converges for at most eight rounds and then returns `app.sync.paused`.
- The unlock commands require provider access. A launch with a stored key blob can restore the session from the local projection, but any rebuild needs the cloud.
- A secondary account whose credential cannot be restored is skipped during create or rebuild. Creation still succeeds, but that account stays unavailable until it is reconnected.
- Master move picks the smallest active account id, not a user choice. The role swap makes the old Master `Secondary` and the target `Master`; the old account is then removed. No new `Backup` is assigned by the move.
- Five recovery copies protect keys, not metadata or file content. They do not make the vault or files redundant across accounts.

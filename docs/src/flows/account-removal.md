# Account removal

This flow covers the two account actions in the Accounts screen: disconnect, which stops using an account but keeps it, and remove, which deletes the account through the Master-move, part-migration, or plain-removal path.

## Trigger

Disconnect and Remove from vault are context-menu items on an account card, built by `account_menu_items` in `crates/ui-nsh/src/components/accounts.rs`. Both are offered for every account whose role is not `Master`; a Master card shows only a disabled "Master account" item. The account status is not checked, so an active account can be disconnected or removed, and the desktop asks for no typed confirmation.

Disconnect submits `Command::DisconnectAccount { account_id }`. The core refuses the Master with `app.account.master_disconnect_forbidden` (`accounts::disconnect` in `crates/app/src/accounts/removal.rs`). It keeps the account row and its files; it only stops using the account until it is reconnected.

Remove submits `Command::RemoveAccount { account_id }`. The core accepts an active or a disconnected account and routes it by role and stored parts: a Master goes through the Master move, an account named by any part through the part migration, and every other account through the plain removal. The CLI (`unifs-cli remove-account <identifier>`) can submit the same command.

A disconnected account that still holds parts has no runtime provider, so the migration cannot read its parts. It must be reconnected before that removal can succeed.

The account role and its stored parts select the removal path. The Master account holds the authoritative vault objects and the Key Envelope. A Secondary account normally holds file parts. The Backup account receives the mirror of the Master Vault after each commit. Exactly one account is Master. No code reassigns Backup when it is removed or promoted; only the Master role moves.

Remove has a no-vault form. An account connected before the vault exists lives in the bootstrap namespace and has no vault objects. Its removal deletes its bootstrap credential, its account row, and its pending provider session. The first bootstrap account is created with role `Master`, and the desktop hides both account actions for a Master, so the desktop reaches this form only for later bootstrap accounts; the CLI can remove any of them.

```mermaid
flowchart TD
    A["Account card context menu"] --> B{"Role is Master?"}
    B -->|"yes"| C["Disabled Master account item"]
    B -->|"no"| D["Disconnect: Command::DisconnectAccount"]
    B -->|"no"| E["Remove: Command::RemoveAccount"]
    E --> H{"Vault exists?"}
    H -->|"no"| I["remove_bootstrap"]
    H -->|"yes"| J{"Role or stored parts"}
    J -->|"Master"| K["remove_master"]
    J -->|"holds parts"| L["remove_secondary"]
    J -->|"otherwise"| M["finish_removal"]
```

## Steps

1. **`ui-nsh` → `protocol` (entry).** The Accounts screen wraps `Command::DisconnectAccount` or `Command::RemoveAccount` in a `CommandEnvelope` with a new `RequestId` and awaits the terminal event. There is no local validation before the submit.

2. **`protocol` → `app` (dispatch).** `dispatch::serve` registers the request in the `OperationRegistry`, sends `RequestEvent::Accepted`, and runs `commands::execute` on the single command worker. Commands are serialized, so no other mutation runs at the same time.

3. **`app` → `vault` and `db` (disconnect commit).** `accounts::disconnect` requires an unlocked session and an account row. It commits one `VaultOp::AccountUpdated` with `status = Disconnected`. The vault revision advances, the local projection updates, and `after_commit` marks the Backup mirror and compaction due; the dispatcher's maintenance pass then mirrors the Master Vault to the Backup account and may compact it.

4. **`app` → `provider-gdrive` (disconnect revoke).** It takes the account's runtime provider and calls `revoke`. The result is ignored, so a provider failure does not fail the disconnect.

5. **`app` → `credstore` (disconnect credential).** It deletes `CredentialSlot::oauth_account(vault_id, account_id)`. If this fails, the command returns the credstore error (typically `credstore.unavailable`), but the status commit from step 3 is already durable.

6. **`app` → `protocol` → `ui-nsh` (disconnect result).** It updates the runtime record to `Disconnected`, drops the provider and cached location ids, broadcasts `GlobalEvent::AccountStatusChanged`, and returns `CommandResult::AccountDisconnected`. The UI refreshes boot data, which re-reads `GetSessionState` and `ListAccounts`.

7. **`app` → `db` and `credstore` (no-vault removal).** When `state.vault_id` is none, `remove_bootstrap` deletes the bootstrap credential, deletes the account row, clears the bootstrap vault id when no account remains, asks the pending provider to revoke, and drops the pending and deferred entries. It returns `CommandResult::AccountRemoved`. There are no vault objects or parts to move.

8. **`app` → `app` (vault removal dispatch).** Otherwise `accounts::remove_account` requires an unlocked session and an account row. It routes a Master to `master_move::remove_master`, an account named by any part to `migration::remove_secondary`, and every other account to `accounts::finish_removal`.

9. **`app` → `app::master_move` (master removal).** `remove_master` refuses while a `MasterAccountMove` journal is pending, with `app.operation.in_progress`. It requires the source role to be `Master`, otherwise `app.account.master_move_unavailable`. It selects the target as the active account with a provider and the smallest `AccountId` among the other accounts. It also refuses when the source account still holds parts, with `app.account.master_move_unavailable`, before any journal row is written. It loads the Master Vault store from the source provider, creates the target's Vault and Recovery locations, and writes the journal state `started:<target>`.

10. **`master_move` → `provider-gdrive` (copy the vault).** It lists every Vault and Recovery object on the source and copies it to the target. An object with the same name and size already on the target is skipped. After upload it checks the size and, when the provider returns a checksum, the MD5. It then writes the journal state `copied`.

11. **`master_move` → `vault` and `db` (role swap).** It commits one change record with two operations: the source becomes `Secondary` and the target becomes `Master`. The vault revision advances, the projection updates, the runtime roles are updated, and `after_commit` runs. It writes the journal state `roles_committed`.

12. **`master_move` → `provider-gdrive` (delete the old vault).** `mirror_and_drain` repeats up to three rounds: it mirrors every Vault and Recovery object once more, deletes the mirrored objects from the old Master, and stops when a round finds nothing left to mirror. After three non-empty rounds it returns `app.account.master_move_unavailable`. The new Master holds the only copy of the vault objects only when this loop succeeds.

13. **`master_move` → `app` (finish the Master move).** It calls `accounts::finish_removal` and then marks the journal `done`. It resets the sync state to the current session revision, the current time, and the session envelope revision. The cancel flag is checked inside the copy loop and again before the role swap; failures before the final removal call `abandon_move`, which marks the journal failed.

14. **`app` → `storage` (migration plan).** `remove_secondary` refuses while a `Migration` journal is pending. It collects every part stored on the account; if none remains, it goes straight to `finish_removal`. Otherwise it builds `AccountSpace` values for the other active accounts that have a provider, with quota from `account_info`, reserved bytes from the database, and configured headroom. `plan_migration` places each source part whole on the fitting account with the least free space, or splits it across accounts from largest free space down. It derives one operation id from the request id, the first part's file id, and a fixed tag, writes a relocation journal, and reserves the planned bytes per destination.

15. **`migration` → `provider-gdrive` (copy the parts).** For each source part it stats the object, verifies the recorded size, provider checksum, and modification time, opens a download, and reads the bytes in transport pieces. It checks the part length and the recorded BLAKE3 app hash, splits the bytes at the planned segment boundaries, and uploads each part to the destination's Data location. Each finished part becomes a `PartRecord` with a new provider id, cloud object name, provider checksum, and app hash.

16. **`migration` → `vault` and `db` (new part list).** It groups the new records by file, keeps the parts that are not on the leaving account, merges both sets, sorts by byte offset then account id, and re-indexes them. It commits one `PartsSet` per affected file. The vault revision advances, the projection replaces the old part rows, and `after_commit` runs.

17. **`migration` → `provider-gdrive` (delete old parts).** After the commit it deletes the old provider objects from the leaving account. A delete failure is logged and does not stop the removal. It releases the reservations and advances the relocation journal through `OldPartsDeleted` and `Finish`; `migration_commit` had already saved `Reserve`, `Copied`, `Verified` and `Committed`.

18. **`migration` → `app` (finish the migration).** It calls `accounts::finish_removal`, the same final step as every vault removal path.

19. **`app` → `credstore` (credential removal).** `finish_removal` loads the vault-scoped OAuth credential and, when a bootstrap vault id exists, the bootstrap-scoped credential. It deletes both. If either delete fails, it restores both slots and returns the credential-store error before any vault commit.

20. **`app` → `vault` and `db` (account removal).** It commits one `VaultOp::AccountRemoved`. The vault state refuses the operation while any part still references the account (`vault.replay.account_in_use`) and requires exactly one Master to remain (`vault.replay.invariant`). The database refuses while the account still has parts (`db.projection.account_in_use`). On success the account row disappears from the vault and the projection, and `after_commit` runs.

21. **`app` → `credstore` and `app` (local cleanup).** It retries the credential deletions best-effort, logs any failure, and removes the account from the runtime account map and the pending map. It does not call the provider's `revoke`; a vault-account removal only deletes the local credential.

22. **`app` → `protocol` → `ui-nsh` (remove result).** It returns `CommandResult::AccountRemoved`. No account status event is broadcast. The UI refreshes boot data from the command result, so the removed row disappears and the remaining roles are re-read. Removing the last bootstrap account leaves no vault and no accounts, so the UI moves to first use.

```mermaid
flowchart LR
    subgraph mm["Master move journal"]
        M1["started"] --> M2["copied"] --> M3["roles_committed"] --> M4["done"]
    end
    subgraph mg["Migration journal"]
        G1["Reserve"] --> G2["Copied"] --> G3["Verified"] --> G4["Committed"] --> G5["OldPartsDeleted"] --> G6["Finish"]
    end
    M4 --> F["finish_removal"]
    G6 --> F
    F --> R["AccountRemoved"]
```

## Sequence diagram

This shows the disconnect branch, the three removal paths, and the failure branch that stops or rolls back the flow.

```mermaid
sequenceDiagram
    actor U as User
    participant UI as ui-cli
    participant A as app
    participant R as master_move / migration
    participant K as vault + db
    participant P as provider

    U->>UI: Disconnect or Remove
    UI->>A: Command::DisconnectAccount / RemoveAccount
    alt Disconnect
        A->>K: commit AccountUpdated(Disconnected)
        A->>P: revoke; delete local credential
        A-->>UI: AccountDisconnected + AccountStatusChanged
    else Remove, Master
        A->>R: remove_master
        R->>P: copy Vault + Recovery, then delete source after role swap
        R->>K: swap roles, then AccountRemoved
        R-->>UI: AccountRemoved
    else Remove, account holds parts
        A->>R: remove_secondary
        R->>P: copy parts, then delete old parts after commit
        R->>K: commit PartsSet, then AccountRemoved
        R-->>UI: AccountRemoved
    else Remove, no parts or no vault
        A->>K: AccountRemoved or bootstrap row delete
        A-->>UI: AccountRemoved
    end
    alt No target account, provider failure, or rejected commit
        Note over R,K: Before the role swap a Master-move failure abandons its journal; after the swap there is no rollback. Migration rolls back failures inside the copy step; a PartsSet commit failure is resolved against the vault, rolling forward when the record is present and rolling back when it is absent. finish_removal restores credentials.
        A-->>UI: Failed(code)
    end
```

## Failure paths

| Step | Failure | What happens | What the user sees |
| --- | --- | --- | --- |
| Disconnect or vault removal | Vault is locked | The command stops before reading the account. | `app.vault.locked`, “Unlock the vault to continue.” |
| Disconnect | The account is the Master | The command stops before the status commit. | `app.account.master_disconnect_forbidden`; the desktop hides the action for a Master. |
| Disconnect or remove | Account id is unknown | The command stops before any change. | `app.account.not_found`, “That account is not in this vault.” |
| Disconnect commit | Vault or database commit fails | No provider revoke and no credential delete; the runtime record is unchanged. | The account alert with the commit error. |
| Disconnect credential | Credential delete fails | Status and revocation are already done; the credential remains; the runtime record is not updated and no event is sent. | `credstore.unavailable`; after restart the account shows `Disconnected` but its provider cannot be used. |
| No-vault removal | Credential delete fails | The account row and bootstrap vault id stay. | `credstore.unavailable`; the account can be retried. |
| No-vault removal | Database delete fails | The credential is restored and the row stays. | The database error; the account can be retried. |
| Master removal | No other active account with a provider | It stops before the journal and before any copy. | `app.account.master_move_unavailable`, “The master account cannot be moved right now.” |
| Master removal | Source Master is not `Active` or its provider cannot be restored | The target is selected first; then `load_store` fails before the journal and before any copy, so the role does not move. | `app.account.master_move_unavailable` when no target exists, otherwise `app.account.not_found` for a non-active status or `app.account.credential_missing` for a missing provider. |
| Master removal | Another Master move journal is pending | It stops before any change. | `app.operation.in_progress`. |
| Master copy | Provider copy fails or the request is cancelled | The target may hold some copied objects; the source is unchanged; `abandon_move` marks the journal failed, so a later Master removal is not blocked by it. | The provider or cancel code; the Master role has not changed. |
| Master role commit | Vault or database commit fails | No role changes, but copied objects remain; `abandon_move` marks the journal failed. | The commit error; the source is still Master. |
| Master after role commit | Second mirror or source delete fails, or the loop needs more than three rounds | The roles are already swapped. There is no rollback. The old Master may remain as `Secondary` with some vault objects left; `abandon_move` marks the journal failed. | The error code; the vault is already served by the new Master. |
| Master after role commit | Final removal or journal finalisation fails | The roles are swapped and the old account may still exist. The journal stays pending at `roles_committed`, so the next Master move is refused with `app.operation.in_progress` until the daemon's startup recovery abandons it. | The error code. |
| Master removal with own parts | The Master still stores parts | It stops before the journal with `app.account.master_move_unavailable`; a second check after the role swap abandons the move if parts appeared meanwhile. | The same error; no role changes in the normal case. |
| Migration | Another migration journal is pending | It stops before planning. | `app.operation.in_progress`. |
| Migration | The account is `Disconnected` and still holds parts | `prepare_migration` asks for the source provider before writing a journal; a disconnected runtime has none, so it stops with no copy and no journal. | `app.account.not_found`; the account stays disconnected and cannot be removed until it is reconnected. |
| Migration plan | No destination has enough free space | It stops before the journal and reservations; nothing is copied or deleted. | `storage.placement.insufficient_space`; the account stays. |
| Migration copy | Source metadata, size, checksum, length, or app hash does not match | It deletes the segments already copied, applies the relocation journal rollback, releases reservations, and leaves the account in place. | `storage.verify.metadata`, `storage.verify.provider_size`, `storage.verify.checksum`, `storage.verify.download_short`, or `storage.verify.app_hash`. |
| Migration copy | Destination upload or provider call fails | Same rollback as a verification failure. | The provider code, for example `provider.quota_exceeded` or `provider.rate_limited`. |
| Migration commit | `PartsSet` commit fails | The outcome is resolved against the vault. When the intended change record is present the migration continues as committed, finishes the journal and deletes the old parts. When it is absent the unreferenced copied objects are deleted, the reservations released, the relocation journal rolled back, and the account is not removed. | The commit error for an absent record; the removal completes for a present one. |
| Migration commit | The source part list changed since planning | `migration_commit` returns `None`, `rollback_copy` deletes the copied objects and releases the reservations, and the command fails. | `app.operation.in_progress`; the account stays. |
| Migration cleanup | Deleting an old part fails | The failure is logged and the removal continues. | Nothing; an unreferenced object remains on the removed account. |
| Final credentials | Credential delete fails | Both credential slots are restored and the command stops before `AccountRemoved`. | `credstore.unavailable`; the account stays and can be retried. |
| Final commit | `AccountRemoved` is rejected | The credentials are restored; the account stays. In the Master path the role swap is already committed. | `vault.replay.account_in_use`, `vault.replay.invariant`, or `db.projection.account_in_use`. |
| Download after disconnect | A file has a part on the disconnected account | The runtime provider list omits that account, so the download cannot resolve the part. | `storage.provider.missing`, which is a `Bug` kind and falls back to the storage namespace message. |

```mermaid
flowchart TD
    A["Command failure"] --> B{"Durable state already changed?"}
    B -->|"no"| C["Report the code; nothing to undo"]
    B -->|"disconnect status"| D["Credential may remain; runtime not updated"]
    B -->|"master move, pre-swap"| E["abandon_move marks the journal failed"]
    B -->|"master move, post-swap"| F["No rollback; journal can stay pending"]
    B -->|"migration copy"| G["Roll back the copy; release reservations"]
    B -->|"migration commit"| H["Resolve the record: roll forward if present, roll back if absent"]
    B -->|"finish_removal"| I["Restore credentials; account stays"]
```

## Links

Concept pages:

- [Unified virtual drive](../concepts/unified-drive.md): account roles and status.
- [Master Vault](../concepts/master-vault.md): the objects a Master move copies.
- [Vault lifecycle](../concepts/vault-lifecycle.md): removal, migration and Master move among the lifecycle operations.
- [Placement and splitting](../concepts/placement.md): how replacement parts are chosen.
- [Operation journals](../concepts/operation-journals.md): the Master-move and relocation journal states.
- [UI and core message bus](../concepts/ui-bus.md): commands, request events and global events.
- [Error model](../concepts/error-model.md): stable codes and error kinds.
- [Integrity verification](../concepts/integrity.md): size, provider checksum and app hash checks during migration.
- [Provider abstraction](../concepts/provider-abstraction.md): locations, object ids and revocation.
- [Transport, retries and quota](../concepts/transport.md): piece sizes and provider retry behaviour.

Crate pages:

- [ui-nsh](../crates/ui-nsh.md): the Accounts screen and the remove confirmation.
- [app](../crates/app.md): dispatch, disconnect, removal, Master move, migration and commit.
- [protocol](../crates/protocol.md): `DisconnectAccount`, `RemoveAccount`, their results and `AccountStatusChanged`.
- [vault](../crates/vault.md): the account role and part invariants applied by `AccountRemoved`.
- [db](../crates/db.md): the account projection, part rows, journals, reservations and sync state.
- [storage](../crates/storage.md): `plan_migration`, relocation journals and reservations.
- [provider-gdrive](../crates/provider-gdrive.md): object copy, delete, list, stat and revoke.
- [credstore](../crates/credstore.md): the vault-scoped and bootstrap-scoped OAuth credential slots.
- [sync](../crates/sync.md): change-record commits, revision races, mirror names and poll state.
- [types](../crates/types.md): `AccountRole`, `AccountStatus`, `VaultOp` and `AccountRecordPatch`.

Reference pages: [Architecture](../architecture.md), [Runtime](../runtime.md), [Data layout](../data-layout.md), [Glossary](../glossary.md).

Key API items:

| Item | Rustdoc |
| --- | --- |
| Command payloads | [`Command`](../api/protocol/enum.Command.html) |
| Terminal results | [`CommandResult`](../api/protocol/enum.CommandResult.html) |
| Status event | [`AccountStatusChanged`](../api/protocol/struct.AccountStatusChanged.html) |
| Account role | [`AccountRole`](../api/types/enum.AccountRole.html) |
| Account status | [`AccountStatus`](../api/types/enum.AccountStatus.html) |
| Error type and codes | [`AppError`](../api/app/enum.AppError.html) |
| Vault state application | [`VaultState`](../api/vault/struct.VaultState.html) |
| Projection database | [`Database`](../api/db/struct.Database.html) |
| Migration planning | [`plan_migration`](../api/storage/fn.plan_migration.html) |
| Placement input | [`AccountSpace`](../api/storage/struct.AccountSpace.html) |
| Reservation row | [`Reservation`](../api/storage/struct.Reservation.html) |
| Credential slot | [`CredentialSlot`](../api/credstore/enum.CredentialSlot.html) |

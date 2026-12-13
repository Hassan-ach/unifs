# Account removal

This flow covers the two account actions in the Accounts screen: disconnect, which stops using an account but keeps it, and remove, which deletes the account through the Master-move, part-migration, or plain-removal path.

## Trigger

Disconnect is offered for every account whose status is not `Disconnected` **except the Master account** (`crates/ui-gpui/src/shell/accounts_view.rs`). `accounts::disconnect` returns `AppError::MasterDisconnectForbidden` when asked to disconnect the Master (`crates/app/src/accounts/removal.rs:22-24`). The confirmation says that Unifs keeps the account's files but stops using the account until it is reconnected. The command is `Command::DisconnectAccount { account_id }`.

Remove is offered only for an account whose status is `Disconnected`. The user must type the account's `display_identifier` exactly. A Master account also gets a warning that removing it removes the vault entry point for every device. The command is `Command::RemoveAccount { account_id }`.

The core does not require `Disconnected` for removal. `accounts::remove` accepts an active account over the bus, and the removal tests call it that way. Only the UI hides Remove until a disconnect has happened.

That creates a mismatch. Disconnect drops the runtime provider, and the UI offers Remove only after a disconnect. **The Master account cannot be disconnected** (`accounts::disconnect` returns `MasterDisconnectForbidden`), so the disconnected-Master scenario cannot occur. A disconnected account that still holds parts therefore has no provider for migration to use; it must be reconnected before that removal can succeed.

The account role and its stored parts select the removal path. The Master account holds the authoritative vault objects and the Key Envelope. A Secondary account normally holds file parts. The Backup account receives the mirror of the Master Vault after each commit. Exactly one account is Master. No code reassigns Backup when it is removed or promoted; only the Master role moves.

Remove has a no-vault form. An account connected before the vault exists lives in the bootstrap namespace and has no vault objects. Its removal deletes its bootstrap credential, its account row, and its pending provider session.

## Steps

1. **`ui-gpui` → `protocol` (entry).** The Accounts screen submits `Command::DisconnectAccount` or `Command::RemoveAccount` with a new `RequestId` and stores the matching `Intent`. Remove first checks the typed identifier locally; a mismatch produces “Type the account identifier exactly as shown.” and no command.

2. **`protocol` → `app` (dispatch).** `dispatch::serve` registers the request in the `OperationRegistry`, sends `RequestEvent::Accepted`, and runs `commands::execute` on the single command worker. Commands are serialized, so no other mutation runs at the same time.

3. **`app` → `vault` and `db` (disconnect commit).** `accounts::disconnect` requires an unlocked session and an account row. It commits one `VaultOp::AccountUpdated` with `status = Disconnected`. The vault revision advances, the local projection updates, and `after_commit` mirrors the Master Vault to the Backup account and may compact it.

4. **`app` → `provider-gdrive` (disconnect revoke).** It takes the account's runtime provider and calls `revoke`. The result is ignored, so a provider failure does not fail the disconnect.

5. **`app` → `credstore` (disconnect credential).** It deletes `CredentialSlot::oauth_account(vault_id, account_id)`. If this fails, the command returns `credstore.unavailable`, but the status commit from step 3 is already durable.

6. **`app` → `protocol` → `ui-gpui` (disconnect result).** It updates the runtime record to `Disconnected`, drops the provider and cached location ids, broadcasts `GlobalEvent::AccountStatusChanged`, and returns `CommandResult::AccountDisconnected`. The UI refreshes boot data, which re-reads `GetSessionState` and `ListAccounts`.

7. **`app` → `db` and `credstore` (no-vault removal).** When `state.vault_id` is none, `remove_bootstrap` deletes the bootstrap credential, deletes the account row, clears the bootstrap vault id when no account remains, asks the pending provider to revoke, and drops the pending and deferred entries. It returns `CommandResult::AccountRemoved`. There are no vault objects or parts to move.

8. **`app` → `app` (vault removal dispatch).** Otherwise `accounts::remove` requires an unlocked session and an account row. It routes a Master to `master_move::remove_master`, an account named by any part to `migration::remove_secondary`, and every other account to `accounts::finish_removal`.

9. **`app` → `app::master_move` (master removal).** `remove_master` refuses while a `MasterAccountMove` journal is pending, with `app.operation.in_progress`. It requires the source role to be `Master`, otherwise `app.account.master_move_unavailable`. It selects the target as the active account with a provider and the smallest `AccountId` among the other accounts. It loads the Master Vault store from the source provider, creates the target's Vault and Recovery locations, and writes the journal state `started:<target>`.

10. **`master_move` → `provider-gdrive` (copy the vault).** It lists every Vault and Recovery object on the source and copies it to the target. An object with the same name and size already on the target is skipped. After upload it checks the size and, when the provider returns a checksum, the MD5. It then writes the journal state `copied`.

11. **`master_move` → `vault` and `db` (role swap).** It commits one change record with two operations: the source becomes `Secondary` and the target becomes `Master`. The vault revision advances, the projection updates, the runtime roles are updated, and `after_commit` runs. It writes the journal state `roles_committed`.

12. **`master_move` → `provider-gdrive` (delete the old vault).** It mirrors the objects once more and deletes every Vault and Recovery object from the old Master. The new Master now holds the only copy of the vault objects.

13. **`master_move` → `app` (finish the Master move).** It calls `accounts::finish_removal` and then marks the journal `done`. It resets the sync state to the current session revision, the current time, and the session envelope revision.

14. **`app` → `storage` (migration plan).** `remove_secondary` refuses while a `Migration` journal is pending. It collects every part stored on the account; if none remains, it goes straight to `finish_removal`. Otherwise it builds `AccountSpace` values for the other active accounts that have a provider, with quota from `account_info`, reserved bytes from the database, and configured headroom. `plan_migration` places each source part whole on a fitting account or splits it across accounts from largest free space down. It derives one operation id from the request id, the first part's file id, and a fixed tag, writes a relocation journal, and reserves the planned bytes per destination.

15. **`migration` → `provider-gdrive` (copy the parts).** For each source part it stats the object, verifies the recorded size, provider checksum, and modification time, opens a download, and reads the bytes in transport pieces. It checks the part length and the recorded BLAKE3 app hash, splits the bytes at the planned segment boundaries, and uploads each part to the destination's Data location. Each finished part becomes a `PartRecord` with a new provider id, cloud object name, provider checksum, and app hash.

16. **`migration` → `vault` and `db` (new part list).** It groups the new records by file, keeps the parts that are not on the leaving account, merges both sets, sorts by byte offset, and re-indexes them. It commits one `PartsSet` per affected file. The vault revision advances, the projection replaces the old part rows, and `after_commit` runs.

17. **`migration` → `provider-gdrive` (delete old parts).** After the commit it deletes the old provider objects from the leaving account. A delete failure is logged and does not stop the removal. It releases the reservations and finishes the relocation journal.

18. **`migration` → `app` (finish the migration).** It calls `accounts::finish_removal`, the same final step as every vault removal path.

19. **`app` → `credstore` (credential removal).** `finish_removal` loads the vault-scoped OAuth credential and, when a bootstrap vault id exists, the bootstrap-scoped credential. It deletes both. If either delete fails, it restores both slots and returns the credential-store error before any vault commit.

20. **`app` → `vault` and `db` (account removal).** It commits one `VaultOp::AccountRemoved`. The vault state refuses the operation while any part still references the account (`vault.replay.account_in_use`) and requires exactly one Master to remain (`vault.replay.invariant`). The database refuses while the account still has parts (`db.projection.account_in_use`). On success the account row disappears from the vault and the projection, and `after_commit` runs.

21. **`app` → `credstore` and `app` (local cleanup).** It retries the credential deletions best-effort, logs any failure, and removes the account from the runtime account map and the pending map. It does not call the provider's `revoke`; a vault-account removal only deletes the local credential.

22. **`app` → `protocol` → `ui-gpui` (remove result).** It returns `CommandResult::AccountRemoved`. No account status event is broadcast. The UI refreshes boot data from the command result, so the removed row disappears and the remaining roles are re-read. Removing the last bootstrap account leaves no vault and no accounts, so the UI moves to first use.

## Sequence diagram

This shows the disconnect branch, the three removal paths, and the failure branch that stops or rolls back the flow.

```mermaid
sequenceDiagram
    actor U as User
    participant UI as ui-gpui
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
        Note over R,K: Master move keeps its journal; migration rolls back only failures inside the copy step (a PartsSet commit failure leaves copied parts, the journal and reservations in place); finish_removal restores credentials
        A-->>UI: Failed(code)
    end
```

## Failure paths

| Step | Failure | What happens | What the user sees |
| --- | --- | --- | --- |
| Disconnect or vault removal | Vault is locked | The command stops before reading the account. | `app.vault.locked`, “Unlock the vault first.” |
| Disconnect or remove | Account id is unknown | The command stops before any change. | `app.account.not_found`, “That account is no longer connected.” |
| Disconnect commit | Vault or database commit fails | No provider revoke and no credential delete; the runtime record is unchanged. | The account alert with the commit error. |
| Disconnect credential | Credential delete fails | Status and revocation are already done; the credential remains; the runtime record is not updated and no event is sent. | `credstore.unavailable`; after restart the account shows `Disconnected` but its provider cannot be used. |
| Disconnect credential | Credential delete fails | Status and revocation are already done; the credential remains; the runtime record is not updated and no event is sent. | `credstore.unavailable`; after restart the account shows `Disconnected` but its provider cannot be used. |
| No-vault removal | Credential delete fails | The account row and bootstrap vault id stay. | `credstore.unavailable`; the account can be retried. |
| No-vault removal | Database delete fails | The credential is restored and the row stays. | The database error; the account can be retried. |
| Master removal | No other active account with a provider | It stops before the journal and before any copy. | `app.account.master_move_unavailable`, “The vault cannot move because no other account can take it.” |
| Master removal | Source Master is `Disconnected` or its provider cannot be restored | The target is selected first; then `load_store` fails before the journal and before any copy, so the role does not move. | `app.account.master_move_unavailable` when no target exists, otherwise `app.account.not_found` for a non-active status or `app.account.credential_missing` for a missing provider. |
| Master removal | Another Master move journal is pending | It stops before any change. | `app.operation.in_progress`. |
| Master copy | Provider copy fails or the request is cancelled | The target may hold some copied objects; the source is unchanged; the journal stays `started` or `copied` and later master removals are blocked. | The provider or cancel code; the Master role has not changed. |
| Master role commit | Vault or database commit fails | No role changes, but copied objects remain and the journal is not finished. | The commit error; the source is still Master. |
| Master after role commit | Second mirror, source delete, or finish fails | The roles are already swapped. There is no rollback. The old Master may remain as `Secondary`, and its vault objects may already be deleted. The journal stays pending. | The error code; the vault is already served by the new Master. |
| Master removal with own parts | Account still has parts | The roles have already swapped, then `AccountRemoved` is rejected. The old account stays as `Secondary` and its data parts stay in place. | `vault.replay.account_in_use` (Integrity); the account is not removed. |
| Migration | Another migration journal is pending | It stops before planning. | `app.operation.in_progress`. |
| Migration | The account is `Disconnected` and still holds parts | The source provider lookup rejects a non-`Active` account; the journal rollback runs and no part is copied. | `app.account.not_found`; the account stays disconnected and cannot be removed. |
| Migration plan | No destination has enough free space | It stops before the journal and reservations; nothing is copied or deleted. | `storage.placement.insufficient_space`; the account stays. |
| Migration copy | Source metadata, size, checksum, length, or app hash does not match | It deletes the segments already copied, applies the relocation journal rollback, releases reservations, and leaves the account in place. | `storage.verify.metadata`, `storage.verify.provider_size`, `storage.verify.checksum`, `storage.verify.download_short`, or `storage.verify.app_hash`. |
| Migration copy | Destination upload or provider call fails | Same rollback as a verification failure. | The provider code, for example `provider.quota_exceeded` or `provider.rate_limited`. |
| Migration commit | `PartsSet` commit fails | The copied destination objects, the relocation journal, and the reservations remain. The account is not removed and the old parts are not deleted. | The commit error; a retry can copy the parts again. |
| Migration cleanup | Deleting an old part fails | The failure is logged and the removal continues. | Nothing; an unreferenced object remains on the removed account. |
| Final credentials | Credential delete fails | Both credential slots are restored and the command stops before `AccountRemoved`. | `credstore.unavailable`; the account stays and can be retried. |
| Final commit | `AccountRemoved` is rejected | The credentials are restored; the account stays. In the Master path the role swap is already committed. | `vault.replay.account_in_use`, `vault.replay.invariant`, or `db.projection.account_in_use`. |
| Remove confirmation | Typed identifier differs | No command is submitted. | “Type the account identifier exactly as shown.” |
| Download after disconnect | A file has a part on the disconnected account | The runtime provider list omits that account, so the download cannot resolve the part. | `storage.provider.missing`, which is a `Bug` kind and falls back to the storage namespace message. |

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

- [ui-gpui](../crates/ui-gpui.md): the Accounts screen and the remove confirmation.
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

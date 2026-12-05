# First launch and vault creation

## Trigger

The flow starts on a device with no vault yet. `desktop` builds the core against the local database and `ui-gpui` asks the core for the session state and the account list.

`BootSurface` follows the two replies:

- `NoVault` with no accounts gives `FirstUse`, the "Welcome to Unifs" screen.
- `NoVault` with at least one account gives `InterruptedOnboarding`, the "Finish setting up your vault" screen. Accounts are restored at startup. An account whose provider cannot be restored becomes deferred: its database row still appears in the account list, but it has no provider and is not pending.
- A stored vault id is not this flow. The app goes to `Unlock` or `Workspace`.

The `CreateVault` command starts from the "Create a new vault" button (`boot-create`) on the interrupted screen. The first-use screen offers only "Connect account", so at least one account must be connected first. That connection is described in [Connect an account](connect-account.md).

## Steps

1. **`desktop`.** The compiled `RuntimeProfile` selects the config path and data directory. `desktop` loads `config.toml`, creates the data directory, and builds the core with the database at `<data>/unifs.sqlite` and the cache directory beside it. Configuration warnings go to stderr and the default stays in effect. A build failure renders "Unifs cannot start" with a catalog sentence and the error code, then exits with status 1.

2. **`ui-gpui` → `protocol`.** `boot::load` sends `Query::GetSessionState` and `Query::ListAccounts`. The reply is `SessionStateReport` plus `AccountList`, and `boot::decide` maps the pair to a `BootSurface`. The account list is read from the local database, so accounts connected before the vault exists already appear here.

3. **`ui-gpui` → `protocol` → `app`.** The user connects an account. `Command::ConnectAccount` stores a pending account and a credential under the bootstrap vault id. On `AccountConnected` the workspace calls `start_boot`, the account list is no longer empty, and the surface becomes `InterruptedOnboarding`. The full path is on [Connect an account](connect-account.md).

4. **`ui-gpui`.** "Create a new vault" calls `begin_create`: it creates the password and confirmation inputs, seeds the form with `Query::GetSettings`, and shows the form "Create your vault". The switch "Encrypt files by default" changes `encryption_default`. `submit_create` sends `Command::CreateVault { password, encryption_default }` only when the password is non-empty and equal to the confirmation.

5. **`protocol`.** `Bus::submit` takes a new `RequestId`, wraps the command in a `CommandEnvelope`, and submits it on the command channel. The core records the operation as a mutation and sends `RequestEvent::Accepted`. One command runs at a time on the command worker. `commands::execute` routes `CreateVault` to `vault_flow::create`.

6. **`app`.** `prepare_create_context` refuses when a session exists or the database already stores a vault id, with `app.vault.exists`. It restores deferred accounts first and logs a warning per account that stays unavailable. With no pending and no connected account it returns `app.account.none_connected`, or the deferred-restore error when one occurred. The Master account is the first pending account in `pending_order`, then the first pending account, then the first connected account. The ordered pending list and the roles `Master`, `Backup` (second entry, when it is not the Master) and `Secondary` are fixed here, together with a new random `VaultId`.

7. **`app` → `credstore`.** `RebindSession::begin` loads each ordered pending account's credential from `oauth_account(bootstrap_vault_id, account_id)` and restores a provider with a credential-update sink that follows the move. A missing Master credential returns `app.account.credential_missing`; an unrestorable master returns the provider error. A missing or unrestorable secondary is skipped with a warning. `commit` copies each credential to `oauth_account(new_vault_id, account_id)`; a store failure rolls the copies back and returns the `credstore` error. The core then replaces the pending providers, snapshots the rebind finalizations, captures the previous key state, and sets `vault_id`.

8. **`app` → `provider-gdrive`.** `prepare_fresh_vault` gets the Master provider and calls `ensure_location` for `LocationKind::Vault` and `LocationKind::Recovery`. On Google Drive this creates `Unifs`, `Unifs/Vault` and `Unifs/Recovery` when missing. Both locations must list no objects, otherwise the flow returns `app.vault.exists`.

9. **`app` → `crypto`.** The core generates the Vault Key and the File Key at version 1 and seals the `EnvelopeKeys` with `seal_envelope` at `EnvelopeRevision(1)`, using the Argon2id policy and limits from configuration. It generates five `RecoveryKey` values and builds the metadata root node (nil UUID, name `Unifs`). Account records carry the roles from step 6, the provider identity and the reported quota; a deferred account's existing record is copied from the database. `StorageConfig::new_vault_default` holds the chosen encryption default. The snapshot has `vault_id`, format version 1, vault revision 0, Vault Key version 1, the account records, the root node, no parts and no pending operations, and is encoded with `vault::encode_snapshot` under the Vault Key.

10. **`app` → `db`.** Before any upload, `set_recovery_acknowledged(vault_id, false)` writes the device-local marker. A crash after the database write and before `Done` leaves the set unacknowledged: the Security screen warns when all five copies are present, and the five keys are not shown again.

11. **`app` → `provider-gdrive`.** `upload_fresh_vault` uploads in this order: `envelope-00000000000000000001`, then for each recovery key its sealed copy under the 32-hex lookup id in `Unifs/Recovery`, then `snapshot-00000000000000000000`. Any failure deletes every object uploaded so far and returns the provider error.

12. **`app` → `credstore`, `db`.** The core builds `VaultSession` and an `AppliedLog` at revision 0, then `save_keys` writes the key blob to the `vault_keys(vault_id)` slot. A keyring failure only marks the credential store unavailable; it does not fail the flow, and the keys stay in memory. The sync state is set to remote revision 0, last poll now and envelope revision 1. `initialize_vault_with_snapshot` writes vault id, device id, storage config, recovery lookups and sync state, and rebuilds the local projection in one transaction. A failure here deletes the uploaded objects.

13. **`app`.** `publish_created` installs the session and the account runtimes, finishes the rebind (deletes the bootstrap credential slots, and clears the bootstrap vault id when no pending or deferred account remains). It mirrors the vault to the Backup account when one exists, and broadcasts `VaultUnlocked`, `RecoveryStatusChanged` (5 of 5) and `SyncStateChanged` (idle, revision 0). The terminal event is `CommandResult::VaultCreated` with the vault id, the encryption default and the five recovery keys. The local database stores the lookup ids, never the keys themselves.

14. **`ui-gpui`.** On `Completed(VaultCreated)` the workspace stores the vault id, drops the form, sets the session to `Unlocked`, and opens the non-closable dialog "Save your recovery keys". The dialog warns "Save these five keys now. They will not be shown again.", lists the five keys with a copy button each, and offers "Done".

15. **`ui-gpui` → `protocol` → `app`.** "Done" sends `Command::AcknowledgeRecoveryKeys` (`Intent::AcknowledgeRecoveryKeys`). The core requires an unlocked session (`app.vault.locked` otherwise), resolves the vault id, calls `set_recovery_acknowledged(vault_id, true)`, and returns `CommandResult::RecoveryKeysAcknowledged`.

16. **`ui-gpui`.** On `RecoveryKeysAcknowledged` the dialog is dismissed, the recovery keys held by the UI are dropped, and the workspace stays `Unlocked`.

Only accounts that were pending before creation receive a role. With the current screens a vault created on first launch has one `Master` and no `Backup`, because the interrupted screen has no "Connect account" action. Later accounts are connected from the Accounts screen as `Secondary`.

## Sequence diagram

This shows the create command from the form through the cloud upload to the key dialog, with the cleanup branch when an upload or the database write fails.

```mermaid
sequenceDiagram
    participant U as User
    participant UI as ui-gpui
    participant B as protocol bus
    participant A as app
    participant C as crypto
    participant G as provider-gdrive
    participant K as credstore
    participant D as db

    U->>UI: Create vault (password, encryption default)
    UI->>B: Command::CreateVault
    B->>A: commands::execute
    A->>A: prepare_create_context, RebindSession begin and commit
    A->>G: ensure Vault and Recovery, list (must be empty)
    A->>C: seal envelope revision 1, five recovery copies, encode snapshot
    A->>G: upload envelope, five recovery copies, snapshot
    A->>K: save keys
    A->>D: initialize_vault_with_snapshot
    A-->>B: CommandResult::VaultCreated with five keys
    B-->>UI: Completed
    UI->>U: Save your recovery keys dialog
    U->>UI: Done
    UI->>B: Command::AcknowledgeRecoveryKeys
    B->>A: set_recovery_acknowledged(true)
    A-->>UI: RecoveryKeysAcknowledged
    alt upload or database write fails
        A->>G: delete every uploaded object
        A->>A: rollback rebind, credentials and key state
        A-->>UI: Failed with an error code
        UI->>U: form alert with the catalog message
    end
```

## Failure paths

| Point of failure | Code | What the user sees |
| --- | --- | --- |
| The data directory cannot be created | none | "Unifs cannot start" with the directory path and the OS error; exit status 1 |
| The core cannot be built | the builder's error code, for example `app.database.unavailable` | "Unifs cannot start", the catalog sentence, the code and a Close button; exit status 1 |
| Boot queries fail | the query's error code, for example `protocol.bus.query.closed` | `Failed` surface with the message and a Retry button |
| Create is submitted with an empty or different confirmation | none | The command is not sent; the form shows "The passwords do not match." |
| A session or stored vault id already exists | `app.vault.exists` | "A vault already exists on these accounts." |
| No pending and no connected account | `app.account.none_connected` | "Connect a storage account first." |
| The Master bootstrap credential is missing | `app.account.credential_missing` | "This account needs to be connected again before the vault can continue." |
| The Master credential cannot be restored | `provider.*` | The provider message; nothing was written |
| A secondary credential is missing or cannot be restored | none | Creation continues; that account is skipped with a warning and has no provider |
| Copying a credential to the vault slot fails | `credstore.*` | "The system credential store is unavailable. Check the system keyring."; copies are rolled back |
| Vault or Recovery location cannot be created or listed | `provider.*` | The provider message; credentials are rolled back |
| The location already holds an object | `app.vault.exists` | "A vault already exists on these accounts."; nothing is uploaded |
| Envelope, recovery-copy or snapshot encoding fails | `crypto.*` | "The encrypted data could not be verified. Try again, or restore from a recovery key." |
| An upload fails | `provider.*`, for example `provider.quota_exceeded` or `provider.transient` | The provider message; every uploaded object is deleted and the credential copies are rolled back |
| A database write fails | `db.*` | "The local index could not be read or updated. Restart the app."; uploaded objects are deleted |
| The app crashes after an upload but before the database write | `app.vault.exists` on the retry | The uploaded objects remain in `Unifs/Vault` and `Unifs/Recovery`; the next create is refused until they are removed |
| The key blob cannot be written to the keyring | none | Creation succeeds, with the key blob only in memory; the next start cannot restore the session and shows Unlock |
| The Backup mirror fails | the mirror error is ignored | Creation succeeds; the next commit tries the mirror again |
| `AcknowledgeRecoveryKeys` runs without an unlocked session | `app.vault.locked` | "Unlock the vault first." |
| `AcknowledgeRecoveryKeys` fails | `db.*` | The dialog stays open and `Done` can be pressed again. The dialog was opened with no failure text and is not rebuilt, so no message appears in it; it also has no close button, so a repeated failure needs a restart or closing the window |
| The command bus is full or closed at submit | `protocol.bus.command.full`, `protocol.bus.command.closed` | The form alert shows the catalog message |
| The request stream ends without a result | `protocol.bus.request_stream.closed` | "An operation ended without a result. Restart the app." |

A device that starts with no local vault cannot attach to a vault that already exists in the connected account. The interrupted screen offers only create, reconnect and remove; there is no restore action. Creation is then refused with `app.vault.exists`.

## Links

Concepts:

- [Vault lifecycle](../concepts/vault-lifecycle.md)
- [Master Vault](../concepts/master-vault.md)
- [Key hierarchy](../concepts/key-hierarchy.md)
- [Recovery keys](../concepts/recovery-keys.md)
- [UI and core message bus](../concepts/ui-bus.md)
- [Ports and injection](../concepts/ports-and-injection.md)
- [Configuration](../concepts/configuration.md)
- [Error model](../concepts/error-model.md)

Architecture and layout:

- [Architecture](../architecture.md)
- [Runtime](../runtime.md)
- [Data layout](../data-layout.md)
- [Glossary](../glossary.md)

Crates:

- [desktop](../crates/desktop.md)
- [ui-gpui](../crates/ui-gpui.md)
- [app](../crates/app.md)
- [protocol](../crates/protocol.md)
- [crypto](../crates/crypto.md)
- [db](../crates/db.md)
- [provider-gdrive](../crates/provider-gdrive.md)

Key API items:

| Item | Rustdoc |
| --- | --- |
| `Command`, `CommandResult` | [enum.Command.html](../api/protocol/enum.Command.html), [enum.CommandResult.html](../api/protocol/enum.CommandResult.html) |
| `RequestEvent`, `GlobalEvent` | [enum.RequestEvent.html](../api/protocol/enum.RequestEvent.html), [enum.GlobalEvent.html](../api/protocol/enum.GlobalEvent.html) |
| `AppError` | [enum.AppError.html](../api/app/enum.AppError.html) |
| `seal_envelope`, `EnvelopeKeys` | [fn.seal_envelope.html](../api/crypto/fn.seal_envelope.html), [struct.EnvelopeKeys.html](../api/crypto/struct.EnvelopeKeys.html) |
| `seal_recovery_copy`, `derive_recovery_lookup` | [fn.seal_recovery_copy.html](../api/crypto/fn.seal_recovery_copy.html), [fn.derive_recovery_lookup.html](../api/crypto/fn.derive_recovery_lookup.html) |
| `SnapshotPayload` | [struct.SnapshotPayload.html](../api/types/struct.SnapshotPayload.html) |
| `Database` | [struct.Database.html](../api/db/struct.Database.html) |
| `BootSurface`, `CreateVault` | [enum.BootSurface.html](../api/ui_gpui/boot/enum.BootSurface.html), [struct.CreateVault.html](../api/ui_gpui/onboarding/struct.CreateVault.html) |
| `Onboarding`, `RecoveryKeys` | [struct.Onboarding.html](../api/ui_gpui/onboarding/struct.Onboarding.html), [struct.RecoveryKeys.html](../api/ui_gpui/recovery_keys/struct.RecoveryKeys.html) |
| `Workspace` | [struct.Workspace.html](../api/ui_gpui/shell/struct.Workspace.html) |

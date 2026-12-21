# First launch and vault creation

## Trigger

The flow starts on a device with no vault yet. `unifsd` builds the core against the local database. A client asks for session state and the account list.

`Query::GetSessionState` decides the desktop surface:

- `NoVault` shows Create your vault. Step 1 connects Google Drive; step 2 chooses a password and the encryption default.
- `Locked` is the unlock flow, not this page.
- `Unlocked` is Files, Accounts, Settings and Operations.

At least one account must be connected before `CreateVault` succeeds (`app.account.none_connected` otherwise). That connection is described in [Connect an account](connect-account.md). Accounts restored at daemon startup still appear in `Query::ListAccounts`. An account whose provider cannot be restored becomes deferred: its database row still appears, but it has no provider and is not pending.

```mermaid
flowchart TD
    A["Client: GetSessionState"] --> B{"SessionState"}
    B -->|"NoVault"| C["Create your vault: connect, then password"]
    B -->|"Locked"| D["Unlock flow"]
    B -->|"Unlocked"| E["Files, Accounts, Settings, Operations"]
    C --> F{"At least one account connected?"}
    F -->|"no"| G["CreateVault fails app.account.none_connected"]
    F -->|"yes"| H["CreateVault proceeds"]
```

## Steps

1. **`daemon`.** `unifsd` loads `config.toml`, creates the data directory, and builds the core with the database at `<data>/unifs.sqlite` and the cache directory beside it. Configuration warnings go to stderr and the default stays in effect. A build failure is reported on stderr and the process exits.

2. **`ui-nsh` → `protocol`.** After connecting to `unifsd`, the app sends `Query::GetSessionState`. `NoVault` renders Create your vault. The create screen also sends `Query::ListAccounts` to decide whether storage is ready.

3. **`ui-nsh` → `protocol` → `app`.** Connect Google Drive submits `Command::ConnectAccount`. That stores a pending account and a credential under the bootstrap vault id. The full path is on [Connect an account](connect-account.md).

4. **`ui-nsh`.** With at least one account, the form asks for password, confirmation and encryption default. It sends `Command::CreateVault { password, encryption_default }` only when the password is non-empty and equal to the confirmation; otherwise it shows `Passwords do not match` or `Password cannot be empty`.

5. **`protocol`.** The client wraps the command in a `CommandEnvelope` with a new `RequestId` and submits it. The core records the operation as a mutation and sends `RequestEvent::Accepted`. One command runs at a time on the command worker. `commands::execute` routes `CreateVault` to `vault_flow::create`.

6. **`app`.** `prepare_create_context` refuses when a session exists or the database already stores a vault id, with `app.vault.exists`. It restores deferred accounts first and logs a warning per account that stays unavailable. With no pending and no connected account it returns `app.account.none_connected`, or the deferred-restore error when one occurred. The Master account is the first pending account in `pending_order`, then the first pending account, then the first connected account. The ordered pending list and the roles `Master`, `Backup` (second entry, when it is not the Master) and `Secondary` are fixed here, together with a new random `VaultId`.

7. **`app` → `credstore`.** `RebindSession::begin` loads each ordered pending account's credential from `oauth_account(bootstrap_vault_id, account_id)` and restores a provider with a credential-update sink that follows the move. A missing Master credential returns `app.account.credential_missing`; an unrestorable master returns the provider error. A missing or unrestorable secondary is skipped with a warning. `commit` copies each credential to `oauth_account(new_vault_id, account_id)`; a store failure rolls the copies back and returns the `credstore` error. The core then replaces the pending providers, snapshots the rebind finalizations, captures the previous key state, and sets `vault_id`.

8. **`app` → `provider-gdrive`.** `prepare_fresh_vault` gets the Master provider and calls `ensure_location` for `LocationKind::Vault` and `LocationKind::Recovery`. On Google Drive this creates `Unifs`, `Unifs/Vault` and `Unifs/Recovery` when missing. Both locations must list no objects, otherwise the flow returns `app.vault.exists`.

9. **`app` → `crypto`.** The core generates the Vault Key and the File Key at version 1 and seals the `EnvelopeKeys` with `seal_envelope` at `EnvelopeRevision(1)`, using the Argon2id policy and limits from configuration. It generates five `RecoveryKey` values and builds the metadata root node (nil UUID, name `Unifs`). Account records carry the roles from step 6, the provider identity and the reported quota; a deferred account's existing record is copied from the database. `StorageConfig::new_vault_default` holds the chosen encryption default. The snapshot has `vault_id`, format version 1, vault revision 0, Vault Key version 1, the account records, the root node, no parts and no pending operations, and is encoded with `vault::encode_snapshot` under the Vault Key.

10. **`app` → `db`.** Before any upload, `set_recovery_acknowledged(vault_id, false)` writes the device-local marker. A crash after the database write and before `Done` leaves the set unacknowledged. The five keys from that create are not shown again on the create screen.

11. **`app` → `provider-gdrive`.** `upload_fresh_vault` uploads in this order: `envelope-00000000000000000001`, then for each recovery key its sealed copy under the 32-hex lookup id in `Unifs/Recovery`, then `snapshot-00000000000000000000`. Any failure deletes every object uploaded so far and returns the provider error.

12. **`app` → `credstore`, `db`.** The core builds `VaultSession` and an `AppliedLog` at revision 0, then `save_keys` writes the key blob to the `vault_keys(vault_id)` slot. A keyring failure only marks the credential store unavailable; it does not fail the flow, and the keys stay in memory. The sync state is set to remote revision 0, last poll now and envelope revision 1. `initialize_vault_with_snapshot` writes vault id, device id, storage config, recovery lookups and sync state, and rebuilds the local projection in one transaction. A failure here deletes the uploaded objects.

13. **`app`.** `publish_created` installs the session and the account runtimes, finishes the rebind (deletes the bootstrap credential slots, and clears the bootstrap vault id when no pending or deferred account remains and no bootstrap credential is left). It marks the Backup mirror due, and broadcasts `VaultUnlocked`, `RecoveryStatusChanged` (5 of 5) and `SyncStateChanged` (idle, revision 0). The terminal event is `CommandResult::VaultCreated` with the vault id, the encryption default and the five recovery keys. The local database stores the lookup ids, never the keys themselves.

14. **`ui-nsh`.** On `Completed(VaultCreated)` the app reloads session state. The session is `Unlocked` and the window shows Files, Accounts, Settings and Operations. Recovery keys from this command are not shown on this screen; Settings can regenerate or download a later set.

Only accounts that were pending before creation receive a role. A vault created after a single Google Drive connect has one `Master` and no `Backup`. Later accounts are connected from the Accounts screen as `Secondary`.

```mermaid
flowchart TD
    A["Daemon: config, data dir, core"] --> B["CreateVault"]
    B --> C["prepare_create_context: roles and VaultId"]
    C --> D["RebindSession: move bootstrap credentials"]
    D --> E["Ensure Vault and Recovery, must be empty"]
    E --> F["Crypto: keys, envelope 1, five copies, snapshot"]
    F --> G["Upload envelope, recovery copies, snapshot"]
    G --> H["save_keys; initialize_vault_with_snapshot"]
    H --> I["publish_created: session and runtimes"]
    I --> J["VaultCreated"]
    D -->|"copy fails"| K["Roll back: restore credentials, delete uploaded objects"]
    G -->|"upload fails"| K
    H -->|"database fails"| K
```

## Sequence diagram

This shows the create command from the form through the cloud upload, with the cleanup branch when an upload or the database write fails.

```mermaid
sequenceDiagram
    participant U as User
    participant UI as ui-cli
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
    alt upload or database write fails
        A->>G: delete every uploaded object
        A->>A: rollback rebind, credentials and key state
        A-->>UI: Failed with an error code
        UI->>U: form alert with the catalog message
    else uploaded and stored
        A->>K: save keys
        A->>D: initialize_vault_with_snapshot
        A-->>B: CommandResult::VaultCreated with five keys
        B-->>UI: Completed
        UI->>U: workspace; this screen does not show the returned keys
        Note over UI: the CLI prints the keys and offers a separate acknowledge-recovery-keys command
    end
```

## Failure paths

| Point of failure | Code | What the user sees |
| --- | --- | --- |
| The data directory cannot be created | none | `unifsd` prints the error to stderr and exits with status 1 |
| The core cannot be built | the builder error code, for example `app.database.unavailable` | `unifsd` prints the error to stderr and exits with status 1 |
| Boot queries fail | the query's error code, for example `protocol.bus.query.closed` | The "Cannot read vault status" stage with the message and a **Try again** button |
| Create is submitted with an empty password or a different confirmation | none | The command is not sent; the form shows `Passwords do not match` or `Password cannot be empty` |
| A client submits Create with an empty password | `app.vault.password_required` | The core refuses before any work; the client shows the kind hint `Check your input and try again` with the code |
| A session or stored vault id already exists | `app.vault.exists` | "A vault already exists on this device. Unlock it to continue." |
| No pending and no connected account | `app.account.none_connected` | "Connect Google Drive in Accounts before creating a vault." |
| The Master bootstrap credential is missing | `app.account.credential_missing` | "This account needs to be signed in again." |
| The Master credential cannot be restored | `provider.*` | The provider message; nothing was written |
| A secondary credential is missing or cannot be restored | none | Creation continues; that account is skipped with a warning and has no provider |
| Copying a credential to the vault slot fails | `credstore.*` | the credstore code with its error-kind hint; copies are rolled back |
| Vault or Recovery location cannot be created or listed | `provider.*` | The provider message; credentials are rolled back |
| The location already holds an object | `app.vault.exists` | "A vault already exists on this device. Unlock it to continue."; nothing is uploaded |
| Envelope, recovery-copy or snapshot encoding fails | `crypto.*` | the crypto code with its error-kind hint |
| An upload fails | `provider.*`, for example `provider.quota_exceeded` or `provider.transient` | The provider message; every uploaded object is deleted and the credential copies are rolled back |
| A database write fails | `db.*` | the database code with its error-kind hint; uploaded objects are deleted |
| The app crashes after an upload but before the database write | `app.vault.exists` on the retry | The uploaded objects remain in `Unifs/Vault` and `Unifs/Recovery`; the next create is refused until they are removed |
| The key blob cannot be written to the keyring | none | Creation succeeds, with the key blob only in memory; the next start cannot restore the session and shows Unlock |
| The Backup mirror fails | the mirror error is ignored | Creation succeeds; the next commit tries the mirror again |
| `AcknowledgeRecoveryKeys` runs without an unlocked session | `app.vault.locked` | "Unlock the vault to continue." |
| `AcknowledgeRecoveryKeys` fails | `db.*` | The device-local flag stays unset; the client can retry the command |
| The command bus is full or closed at submit | `protocol.bus.command.full`, `protocol.bus.command.closed` | The form alert shows the catalog message |
| The request stream ends without a result | `protocol.bus.request_stream.closed` | `command event stream closed` |

A device that starts with no local vault but connected accounts probes their `Unifs/Vault` and `Unifs/Recovery` locations when the client asks for the session state. If either location holds an object, the core reports `SessionState::Locked` and the client shows Unlock instead of Create, so the vault can be rebuilt from the cloud. Creation is still refused with `app.vault.exists` when objects exist, and that refusal records the remote vault so the next session query reports `Locked`. The desktop switches to Unlock when creation is refused with `app.vault.exists`.

```mermaid
flowchart TD
    A["Create failure"] --> B{"Stage"}
    B -->|"daemon start"| C["stderr; exit status 1"]
    B -->|"form input"| D["No command; inline password message"]
    B -->|"preconditions"| E["vault.exists, account.none_connected or credential_missing"]
    B -->|"credential rebind"| F["credstore.*; copies rolled back"]
    B -->|"locations or crypto"| G["provider.* or crypto.*; credentials rolled back"]
    B -->|"upload"| H["Delete uploaded objects; roll back copies"]
    B -->|"database write"| I["Delete uploaded objects"]
    B -->|"keyring"| J["Creation succeeds; keys stay in memory"]
```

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

- [daemon](../crates/daemon.md)
- [ui-nsh](../crates/ui-nsh.md)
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
| `SessionState` | [enum.SessionState.html](../api/protocol/enum.SessionState.html) |

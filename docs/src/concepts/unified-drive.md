# Unified virtual drive

## What it is

Unifs presents one file tree over several cloud accounts. The tree and its metadata live in a vault; file contents are split into parts and placed across the accounts. An account role records which account holds the vault, which account mirrors it, and which accounts only hold data.

The drive is virtual in two ways: names and folders exist only in the vault, and one file can span accounts without the user seeing a boundary.

```mermaid
flowchart TD
    U["user: one tree"] --> T["names and folders<br/>exist only in the vault"]
    U --> F["one file"]
    F --> P1["part 0"]
    F --> P2["part 1"]
    P1 --> A1["account A"]
    P2 --> A2["account B"]
    T --> V["vault on the Master account<br/>mirrored to the backup"]
```

## Why the project uses it

One cloud account has one quota and one failure domain. A user with several Google accounts wants one library and the combined space. Splitting a file into parts also stores a file larger than the free space of any single account.

Roles make the vault entry point explicit. Every device reads the same Master account to find the current snapshot and change records. A backup account keeps a second copy of those vault objects, so losing the Master account does not immediately lose the catalogue. The object formats are described in [Master Vault](master-vault.md).

```mermaid
flowchart TD
    P["one account: one quota, one failure domain"] --> R["several accounts, one library"]
    R --> S["combined space"]
    R --> F["file split into parts"]
    F --> G["file larger than any single account"]
    R --> RO["explicit roles"]
    RO --> M["Master: vault entry point"]
    RO --> B["backup: second copy of the catalogue"]
    RO --> SEC["secondary: data only"]
```

## How it works in Unifs

### Account record

After a vault exists, an account is stored as `AccountRecord` in the vault and mirrored in SQLite for queries. Before that, a pending account has only its SQLite bootstrap row, its credential and an in-memory provider.

| Field | Meaning |
| --- | --- |
| `account_id` | Local identifier, a UUID. |
| `provider` | `gdrive` or `local`. |
| `display_identifier` | Account label from the provider, 1 to 320 bytes, stored as NFC. |
| `status` | `active` or `disconnected`. |
| `role` | `master`, `secondary` or `backup`. |
| `total_capacity_bytes` | Last reported total, optional. |
| `used_capacity_bytes` | Last reported usage, optional. |
| `provider_references` | Reserved string map, at most 16 entries; keys at most 64 bytes, values at most 256 bytes. Writers currently store an empty map. |

`Debug` prints the account id, provider, role, status and capacity fields but redacts the display identifier.

### Roles

| Role | Vault duties | Data duties |
| --- | --- | --- |
| Master | Holds the snapshot, change records and envelope in the `Vault` location, and the recovery copies in the `Recovery` location. | Can hold file parts. |
| Backup | Mirrors the Master's vault and recovery objects. | Can hold file parts. |
| Secondary | None. | Can hold file parts. |

The three roles differ in what each account reads and writes.

```mermaid
flowchart LR
    M["Master account"] -->|writes and reads| V["vault objects"]
    M -->|reads| R["recovery copies"]
    B["backup account"] -->|mirrors| V
    B -->|mirrors| R
    M --> D["file parts"]
    B --> D
    S["secondary account"] --> D
```

The vault enforces one Master account. `VaultState` rejects any change that leaves a count other than one, and the database rejects a second Master on insert or update.

Roles are assigned when the vault is created. The first account in the pending order becomes the Master, the second becomes the backup if one exists, and the rest become secondary. An account connected after creation is always secondary. The backup role is not reassigned if that account is removed. A Master move is the one later role change: it swaps Master and Secondary between the source and the target.

### Connecting an account

```mermaid
sequenceDiagram
    participant U as User
    participant C as core
    participant F as ProviderFactory
    participant P as StorageProvider
    participant S as SQLite / vault

    U->>C: ConnectAccount(provider)
    C->>C: provider == factory.identify()
    C->>F: authorize(host)
    F-->>C: display identifier, credentials, provider
    C->>P: account_info
    C->>C: duplicate check under NFC and casefold
    C->>S: store credential in oauth_account slot
    alt no vault yet
        C->>S: bootstrap account row and pending entry
    else vault exists
        C->>S: AccountAdded commits an active secondary
    end
    C-->>U: AccountConnected
```

1. The core checks that the requested provider equals `ProviderFactory::identify`. A different provider fails with `app.provider.unsupported`.
2. `ProviderFactory::authorize` runs the sign-in flow and returns the display identifier, credential bytes and a live provider.
3. `account_info` reads the current display identifier and quota.
4. The display identifier is compared with every known account after NFC normalization and lowercasing. A duplicate fails with `app.account.exists`.
5. The credential is stored in slot `oauth_account(vault_id, account_id)`.
6. With no vault yet, the account becomes pending in SQLite under the bootstrap vault id. With a vault, an `AccountAdded` operation commits an active secondary record.
7. The result is `CommandResult::AccountConnected` with an `AccountSummary`.

Any failure after the credential is stored rolls the credential back. Credential updates that arrive during restore are routed to the same slot.

### Disconnect, reconnect, remove

`DisconnectAccount` requires an unlocked vault. It commits `status = disconnected`, calls `revoke()` on the provider, deletes the credential, and drops the runtime provider. The role does not change. The Master account cannot be disconnected; the command fails with `app.account.master_disconnect_forbidden`.

`ConnectAccount` with `reconnect_account_id` repairs a disconnected account, an account whose credential could not be restored, or an active account while the vault is locked. It authorizes again, rejects a display identifier that belongs to another account, and replaces the credential. Outside the locked-vault repair case, it also updates status, display identifier and quota. Any other case fails with `app.account.not_disconnected`.

`RemoveAccount` has three paths:

- A pending account before any vault is deleted with its credential and bootstrap row.
- A non-Master account with no file parts is removed directly: both credential slots are deleted, then `AccountRemoved` commits.
- An account with file parts is migrated first. Each part is read, checked against its recorded size, provider checksum and modified time, uploaded to the chosen destinations, and verified against the recorded app hash when one exists. `PartsSet` commits the new part list before the old objects are deleted. A failure deletes the copied objects and releases reservations. The journal phases are described in [Operation journals](operation-journals.md).

Removing the Master runs a Master move instead.

### Master move

A Master move is implicit: it is the removal path for the Master account.

```mermaid
flowchart TD
    A["RemoveAccount on the Master"] --> B["require unlocked vault<br/>and no pending master-move journal"]
    B --> C["target = smallest active account id<br/>with a live provider, not the source"]
    C --> D["copy every Vault and Recovery object<br/>with size and MD5 checks"]
    D --> E["one change record:<br/>source becomes secondary, target becomes master"]
    E --> F["copy again, delete the source objects"]
    F --> G["remove source account record and credentials"]
```

1. It requires an unlocked vault and no pending master-move journal.
2. The source must have role `master`.
3. The target is the active account with the smallest `AccountId` and a live provider, excluding the source. If there is no other active account, it fails with `app.account.master_move_unavailable`.
4. Every vault and recovery object is copied to the target's `Vault` and `Recovery` locations, with size and provider-checksum checks.
5. One commit swaps roles: source becomes secondary, target becomes `Master`.
6. The copy runs again, the source's vault and recovery objects are deleted, and the source account record and credentials are removed.

The move checks cancellation only before the role swap. After the swap it completes.

### Placement and capacity

Every active account is a placement candidate, including the Master and backup. `plan_placement` never places two parts of one file in the same account.

```mermaid
flowchart TD
    A["stored size and active accounts"] --> B{"one account fits the rest?"}
    B -- yes --> C["smallest free space that fits<br/>then priority, then account id"]
    B -- no --> D{"sum of free space covers it?"}
    D -- no --> E["storage.placement.insufficient_space"]
    D -- yes --> F["largest free space first<br/>one part per account until covered"]
```

| Case | Choice |
| --- | --- |
| One account has enough free bytes | The account with the smallest free space that still fits the whole file, then priority, then account id. |
| No single account fits | Largest free space first, until the file is covered. |
| Total free space is too small | `storage.placement.insufficient_space`. |

Free bytes are live values: quota is read from each provider at upload time, minus reserved bytes and the configured `placement.headroom` (default 104,857,600 bytes). The splitting rule itself is described in [Placement and splitting](placement.md).

The account list and storage statistics use the stored capacity fields instead. `StorageStatsReport` sums known totals, sums usage with a missing value as zero, and reports `available = total - used`. Each `AccountUsage` also reports the account's reserved bytes.

### Managed folders

Each account has three provider folders, one per location kind. These are managed folders: Unifs creates them and stores their ids as locations.

| Provider | Root | Data | Vault | Recovery |
| --- | --- | --- | --- | --- |
| Google Drive | `Unifs` | `Data` | `Vault` | `Recovery` |
| Local dev | `unifs` | `data` | `vault` | `recovery` |

`ensure_location` creates a missing folder and reuses an existing one. If several folders share the name, the earliest created wins. The resulting folder id is cached in memory per account and re-resolved after a restart.

Before a vault exists, connected accounts are pending. Vault creation rebinds each restorable pending credential from the bootstrap slot to the vault slot and writes the account records with their roles.

## Where it lives in the code

| Area | Crates and paths |
| --- | --- |
| Roles, status, provider id | `crates/types/src/enums.rs` |
| Account record and patch | `crates/types/src/records/account.rs` |
| Account protocol types | `crates/protocol/src/dto.rs`, `crates/protocol/src/result.rs` |
| Connect, reconnect, disconnect, remove | `crates/app/src/accounts/mod.rs`, `crates/app/src/accounts/connect.rs`, `crates/app/src/accounts/removal.rs` |
| Master move | `crates/app/src/master_move.rs` |
| Secondary removal and part migration | `crates/app/src/migration/mod.rs`, `crates/app/src/migration/segment_upload.rs` |
| Role assignment at creation | `crates/app/src/vault_create/` |
| Backup mirror | `crates/app/src/backup.rs` |
| Master lookup, provider lookup, location cache | `crates/app/src/state/session.rs`, `crates/app/src/state/mod.rs` |
| Account summaries and storage statistics | `crates/app/src/queries/mod.rs` |
| Wiring of the single provider factory | `crates/app/src/builder/mod.rs` |
| Part placement | `crates/storage/src/placement.rs` |

Crate pages: [types](../crates/types.md), [protocol](../crates/protocol.md), [app](../crates/app.md), [storage](../crates/storage.md), [provider-gdrive](../crates/provider-gdrive.md), [provider-local](../crates/provider-local.md).

Rustdoc: [AccountRole](../api/types/enum.AccountRole.html), [AccountStatus](../api/types/enum.AccountStatus.html), [ProviderId](../api/types/enum.ProviderId.html), [AccountRecord](../api/types/struct.AccountRecord.html), [AccountSummary](../api/protocol/struct.AccountSummary.html), [plan_placement](../api/storage/fn.plan_placement.html), [AccountSpace](../api/storage/struct.AccountSpace.html), [AccountCapacity](../api/storage/enum.AccountCapacity.html), [LocationKind](../api/provider_api/enum.LocationKind.html), [UnifsAppBuilder](../api/app/struct.UnifsAppBuilder.html).

```mermaid
flowchart TD
    T["types<br/>roles, status, AccountRecord"] --> PR["protocol<br/>command and result DTOs"]
    PR --> APP["app<br/>connect, remove, master move, backup"]
    APP --> ST["storage<br/>placement"]
    APP --> F["single ProviderFactory"]
    F --> G["provider-gdrive"]
    F --> L["provider-local"]
```

## Rules and invariants

1. A vault has exactly one account with role `master`. The vault state rejects any other count, and the database rejects a second Master row.
2. Roles are metadata, not storage classes. Any active account may hold file parts.
3. Only accounts with status `active` are used for provider calls. `state.provider` rejects a disconnected account even if a provider object was restored for it.
4. An account cannot be removed while it still owns file parts. The database rejects that removal; the app migrates the parts first.
5. Removing the Master always moves the vault first. The old Master record and credential are removed at the end.
6. Display identifiers are unique under NFC normalization and lowercasing. The check covers runtime, pending and persisted accounts.
7. Credentials are stored per vault and account, never per provider. Deleting the account deletes the credential.
8. All vault reads use the Master account. `load_store` resolves the Master, then its `Vault` and `Recovery` locations.
9. The backup mirror copies vault and recovery objects only. File parts are never mirrored.
10. A Master move requires another active account. Without one the command fails rather than leaving the vault without an entry point.

```mermaid
flowchart TD
    A["RemoveAccount"] --> B{"role master?"}
    B -- yes --> M["Master move first<br/>needs another active account"]
    M --> Z["remove old master record"]
    B -- no --> C{"pending, no vault?"}
    C -- yes --> D["delete credential and row"]
    C -- no --> E{"owns file parts?"}
    E -- yes --> F["migrate and verify parts"]
    E -- no --> G["delete credentials"]
    F --> G
    G --> H["AccountRemoved"]
```

## Limitations and trade-offs

- **One provider family at runtime.** `CoreState` holds one `ProviderFactory`, and `connect` refuses an account whose provider differs. Mixing Google Drive and another provider in one vault is not possible.
- **No data redundancy.** A file part exists in one account. Losing that account loses the parts stored in it; removal through Unifs migrates them first. The backup account protects the vault catalogue, not file content.
- **The backup role is fixed at creation.** There is no command to promote an account to backup. Remove the backup and the vault keeps one copy of its metadata.
- **A Master move can leave the vault without a backup.** The move sets only the source to secondary and the target to master. If the target held the backup role, no account is backup afterwards.
- **The backup account still stores file parts.** The role does not reserve it for mirroring, so its free space is part of placement.
- **Stored capacity is a snapshot.** Account records are refreshed at connect or reconnect; the storage panel can be stale while uploads still use live quota.
- **A Master move has no resume path.** An interrupted move leaves a pending `master_account_move` journal entry. The next attempt in the same process fails with `app.operation.in_progress`; the recovery pass at daemon startup abandons the entry instead of finishing it.
- **The Master move target is not chosen by the user.** It is the smallest active account id.
- **`provider_references` is unused.** The field is persisted and validated but every writer sets it empty.
- **Cancellation is partial.** A Master move that has already swapped roles cannot be cancelled.

```mermaid
flowchart TD
    A["file content"] --> P["part in one account"]
    P --> L["lost with that account"]
    V["vault catalogue"] --> M["Master"]
    M -->|mirrored| B["backup"]
    B --> S["copy, not a read path"]
    M --> X["losing Master blocks unlock"]
    L --> Y["only protection: migrate before removal"]
```

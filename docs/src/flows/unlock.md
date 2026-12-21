# Unlock

Unlock opens the vault with the password. It reads the Key Envelope from the Master account, then rebuilds the vault from a snapshot and the change records after it. It does not change the Master Vault; it may refresh the Backup mirror.

## Trigger

The unlock screen appears when the core reports `SessionState::Locked`: a vault id is known but no session is open. A launch with no stored key blob, a credential store that cannot restore, or `password_at_launch` set produces this state. A vault detected in a connected account's Vault or Recovery location also reports `Locked` when no local vault id exists, so a device that lost its local state offers Unlock instead of Create.

The user types the password and clicks Unlock. An empty password stays in the form and sends no command (`crates/ui-nsh/src/components/vault_unlock.rs`).

```mermaid
flowchart TD
    A["SessionState::Locked"] --> B["Unlock screen"]
    C["No stored key blob, unrestorable credential store or password_at_launch"] --> A
    B --> D{"Password empty?"}
    D -->|"yes"| E["Stays in form; no command"]
    D -->|"no"| F["Command::UnlockVault"]
```

## Steps

1. **ui-nsh → protocol** — Unlock submits `Command::UnlockVault { password }`. The password travels as `SecretString`. The UI polls the request until a terminal event.

2. **protocol → app** — `dispatch::serve` registers the request id, sends `RequestEvent::Accepted`, and marks the operation running. Unlock is not a mutation, so the registry keeps the request in memory only (`crates/app/src/ops.rs:278-286`). `commands::execute` calls `vault_flow::unlock`.

3. **app → provider-gdrive** — `discover_envelope` picks candidates: the Master account when the vault id is known, otherwise every pending and connected account sorted by id. For each account, `store_for` ensures the Vault and Recovery folders. `VaultStore::envelopes` lists the Vault folder and keeps objects named `envelope-<20 digits>`.

4. **app → provider-gdrive** — For each candidate account, envelopes are tried newest revision first; ties use the earliest `created_at`, then the smallest provider object id. The core downloads each object through `open_download` in 8 MiB chunks.

5. **app → crypto** — `open_envelope` derives the envelope key with Argon2id, expands it with HKDF, authenticates the body and decodes the key lists. An authentication failure means this envelope does not match the password and the next one is tried. Any other crypto error stops discovery.

6. **app → provider-gdrive** — `find_bootstrap_snapshot` lists `snapshot-<20 digits>` objects, newest first, and downloads them one by one.

7. **app → crypto and vault** — For each snapshot the core decodes the container header, selects the Vault Key by the header's key version, and calls `vault::decode_snapshot`. The first snapshot that decodes becomes the base. Its `vault_id` is the vault id. The account that owns the store becomes the Master account of the rebind; if no connected runtime owns it, the core falls back to its Master account choice.

8. **app → sync** — `download_rebuild` lists `change-<20 digits>-<8 hex>` objects and walks vault revisions from the base snapshot revision plus one. At each revision `select_revision_winner` picks the earliest creation time, then the smallest name suffix, then the smallest provider object id. A missing winner, a missing key version, or a failed decode stops the walk and sets `truncated`.

9. **app → vault** — `vault::replay` applies the decoded records in order. The result is the session state at the last applied vault revision. `AppliedLog` stores the winning record name for each revision so polling does not apply it again.

10. **app → credstore** — `save_keys` encodes the recovered key lists as one CBOR blob and stores it under `CredentialSlot::VaultKeys`. With `password_at_launch` true the slot is deleted instead, and the blob stays in memory. A credential-store write failure does not fail unlock.

11. **app → db** — `rebuild_with_sync_state` replaces the local projection in one SQLite transaction: accounts, nodes, parts, pending operations, sync state, one applied journal row per replayed operation, and one rebuild row. Thumbnails returned by the rebuild are written to the cache after the commit.

12. **app → protocol → ui-nsh** — `publish_rebuilt` installs the session, finishes the account rebind, marks the Backup mirror due, and broadcasts `VaultUnlocked`, `RecoveryStatusChanged` and `SyncStateChanged`. It returns `CommandResult::VaultUnlocked { vault_id, envelope_revision, method: UnlockMethod::Password, recovery_keys: None }`. The UI opens the workspace and loads the dashboard.

```mermaid
flowchart TD
    A["UnlockVault"] --> B["List envelopes, newest revision first"]
    B --> C{"open_envelope succeeds?"}
    C -->|"authentication failure"| T["Try next envelope"]
    T --> C
    C -->|"none opens"| D["app.vault.invalid_password"]
    C -->|"yes"| E["Download snapshots; first decodes is base"]
    E --> F["Walk revisions; select winner; replay"]
    F --> G["save_keys"]
    G --> H{"Gap, missing key or decode failure?"}
    H -->|"yes"| I["Rebuild from records read; Conflict"]
    H -->|"no"| J["Rebuild full projection; Idle"]
    I --> K["publish_rebuilt"]
    J --> K
```

## Sequence diagram

It shows a password unlock, the missing-envelope and wrong-password failures, and a truncated replay that still unlocks.

```mermaid
sequenceDiagram
    participant U as User
    participant UI as ui-cli
    participant A as app
    participant C as crypto
    participant P as provider
    participant D as db
    U->>UI: password, Unlock
    UI->>A: Command::UnlockVault
    A->>P: list envelope-* objects
    alt no envelope on a reachable account
        A-->>UI: Failed app.vault.not_found
    else envelopes exist
        loop newest envelope revision first
            A->>C: open_envelope(password)
            C-->>A: EnvelopeKeys or crypto.integrity.aead
        end
        alt no envelope opens
            A-->>UI: Failed app.vault.invalid_password
        else one opens
            A->>P: download snapshot-* and change-*
            A->>C: decode containers and records
            alt gap, missing key version or decode failure
                A->>D: replace projection with the records read
                A-->>UI: VaultUnlocked, SyncStateChanged Conflict
            else contiguous records
                A->>D: replace projection in one transaction
                A-->>UI: VaultUnlocked, RecoveryStatusChanged, SyncStateChanged
            end
        end
    end
```

## Failure paths

| Failure | Core result | User sees |
| --- | --- | --- |
| Empty password | No request sent | Inline "Password cannot be empty" |
| Bus full twice or closed | No request sent | Alert with the bus message |
| No `envelope-*` object on any reachable account | `app.vault.not_found` | Alert: no vault was found for the connected account |
| Vault id is known but no Master account record exists | `app.account.master_missing` | Alert |
| Every envelope fails authentication | `app.vault.invalid_password` | "A vault was found, but that password is not correct." under the password field; the field keeps its text |
| Envelope header, version, KDF or body size is wrong | `crypto.integrity.*` | Alert; discovery stops at that object and does not try later envelopes |
| Vault folder list or envelope download fails | `provider.*` | Alert; discovery aborts instead of trying the next account |
| An account has no usable credential | `app.account.credential_missing` or `app.account.not_found` | Alert only when no envelope was seen on any other account |
| An envelope opens but no snapshot decodes | `app.vault.corrupt` | Alert: the vault data could not be verified |
| A change record is missing, uses an unknown key version, or does not decode | Success | The vault unlocks; the sync line shows "Conflict" |
| A decoded record is rejected by the replay | `vault.*` | Alert; the projection transaction does not start |
| A snapshot account cannot be prepared for the rebind | `app.account.not_found` | Alert; the credential rebind rolls back |
| Snapshot or record data exceeds the decode limit | `app.vault.corrupt` for a snapshot; truncation for a record | Alert, or a conflict unlock for a record |
| SQLite rebuild fails | `db.*` | Alert; the previous projection remains because the transaction did not commit |
| Credential store write fails | Success | Nothing; the key blob remains in memory for this session |

A wrong password and a tampered envelope both fail authentication. Only the discovery context turns that failure into `app.vault.invalid_password`. The database transaction is the commit point for local state: a failure before it leaves the previous projection and no session.

```mermaid
flowchart TD
    A["Unlock failure"] --> B{"Failure"}
    B -->|"empty password or bus"| C["No request sent"]
    B -->|"no envelope or no Master record"| D["app.vault.not_found or app.account.master_missing"]
    B -->|"all envelopes fail auth"| E["app.vault.invalid_password"]
    B -->|"crypto integrity"| F["Discovery stops at that object"]
    B -->|"provider list or download"| G["Discovery aborts; no next account"]
    B -->|"no snapshot decodes"| H["app.vault.corrupt"]
    B -->|"record missing, unknown key or decode"| I["Unlocks; sync line shows Conflict"]
    B -->|"replay rejects record"| J["vault.*; no projection transaction"]
    B -->|"SQLite rebuild"| K["db.*; previous projection remains"]
    B -->|"credential store write"| L["Success; keys stay in memory"]
```

## Links

- Concepts: [UI and core message bus](../concepts/ui-bus.md), [Key hierarchy](../concepts/key-hierarchy.md), [Vault lifecycle](../concepts/vault-lifecycle.md), [Master Vault](../concepts/master-vault.md), [Sync protocol](../concepts/sync-protocol.md), [Local projection](../concepts/local-projection.md), [Integrity verification](../concepts/integrity.md), [Error model](../concepts/error-model.md).
- Crates: [ui-nsh](../crates/ui-nsh.md), [protocol](../crates/protocol.md), [app](../crates/app.md), [provider-gdrive](../crates/provider-gdrive.md), [crypto](../crates/crypto.md), [sync](../crates/sync.md), [vault](../crates/vault.md), [db](../crates/db.md), [credstore](../crates/credstore.md).
- Architecture: [Architecture](../architecture.md), [Runtime](../runtime.md), [Data layout](../data-layout.md), [Glossary](../glossary.md).
- Rustdoc: [`Command`](../api/protocol/enum.Command.html), [`CommandResult`](../api/protocol/enum.CommandResult.html), [`UnlockMethod`](../api/protocol/enum.UnlockMethod.html), [`GlobalEvent`](../api/protocol/enum.GlobalEvent.html), [`open_envelope`](../api/crypto/fn.open_envelope.html), [`EnvelopeKeys`](../api/crypto/struct.EnvelopeKeys.html), [`EnvelopeObjectName`](../api/vault/struct.EnvelopeObjectName.html), [`select_envelope`](../api/sync/fn.select_envelope.html), [`select_revision_winner`](../api/sync/fn.select_revision_winner.html), [`replay`](../api/vault/fn.replay.html), [`Database`](../api/db/struct.Database.html).

Pinned by `unlock_accepts_the_password_and_rejects_a_wrong_one`.

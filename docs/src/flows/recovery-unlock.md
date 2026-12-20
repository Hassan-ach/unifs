# Recovery unlock

Recovery unlock opens the vault with one recovery key and a new password. It reads one recovery copy, checks that the recovered key lists still decrypt the vault, publishes a new Key Envelope, and starts a new recovery set that must be confirmed before the old copies are deleted.

## Trigger

The user is on the unlock screen because the core reports `SessionState::Locked`. The screen shows the password form and, below it, a recovery section with a recovery key field, a new-password field and an "Unlock with recovery key" button.

The form refuses to submit when the key or the new password is empty (`crates/ui-nsh/src/components/vault_unlock.rs`). There is no confirmation field. A valid submit sends `Command::UnlockWithRecoveryKey { recovery_key, new_password }`.

```mermaid
flowchart TD
    A["SessionState::Locked"] --> B["Unlock screen: password and recovery section"]
    B --> C["Recovery key and new password fields"]
    C --> D{"Either field empty?"}
    D -->|"yes"| E["No command"]
    D -->|"no"| F["Command::UnlockWithRecoveryKey"]
```

## Steps

1. **ui-nsh → protocol** — The screen checks that both fields are non-empty, sets `busy`, wraps both values in `SecretString`, and submits the command. It awaits the terminal event and clears the error on success. The protocol client assigns the request id.

2. **protocol → app** — `dispatch::serve` registers the request, sends `RequestEvent::Accepted`, and runs it on the command worker. Recovery unlock is not a mutation, so the registry keeps the request in memory only. `commands::execute` chains `vault_flow::unlock_with_recovery_prepare`, `unlock_with_recovery_publish`, `unlock_with_recovery_start`, `unlock_with_recovery_download` and `unlock_with_recovery_finish`, which call `prepare_recovery_unlock`, `publish_recovery_unlock`, `start_recovery_unlock`, `download_rebuild` and `finish_rebuild`.

3. **app → crypto** — `RecoveryKey::parse` normalizes the key text, checks the alphabet and symbol count, and verifies the BLAKE3 checksum. `derive_recovery_lookup` derives the 16-byte lookup id with HKDF-SHA256 and the label `unifs/recovery/lookup/v1`. The lookup id is written as 32 lowercase hex digits.

4. **app → provider-gdrive** — Candidate accounts are the Master account when the vault id is known; otherwise every pending and connected account, sorted and deduplicated by id. For each store, `find_recovery_all` searches the Recovery location for objects named by the lookup id, and the first store with matches wins. Duplicate objects with the same name are all kept.

5. **app → crypto** — The core downloads each candidate and calls `open_recovery_copy`. It checks the `UNFR` header and version, derives the copy key with the label `unifs/recovery/enc/v1`, and authenticates the body. The first copy that opens yields the `EnvelopeKeys`; none opening means the key does not match any copy.

6. **app → crypto and vault** — `verify_recovery_keys_current` lists snapshots and tries to decode one with the recovered keys. A snapshot whose key version is absent from the recovered lists returns `app.recovery.copy_stale` at once. A snapshot that fails to decode is skipped; if no snapshot decodes, the copy is stale. This check runs before any envelope is written.

7. **app → sync and crypto** — `select_envelope` chooses the current Key Envelope by the highest envelope revision; ties use the earliest creation time, then the smallest provider object id. With no envelope the result is `app.vault.not_found`. The core seals the same key lists under the new password at the current revision plus one.

8. **app → provider-gdrive** — `publish_envelope` uploads `envelope-<20 digits>`, relists the envelope objects, and selects the winner again. If another object wins, the upload is deleted and the result is `app.envelope.conflict`. Otherwise the new envelope is current.

9. **app → crypto and provider-gdrive** — The five recovery keys are generated and each copy is sealed and uploaded to the Recovery location under its derived lookup id. Then `start_recovery_unlock` rejects the published envelope when the session's envelope revision is already at or above it: the envelope upload is discarded and the result is `app.envelope.conflict`. Otherwise it journals `generated` with the new and previous lookup ids, then journals `new_copies_uploaded`. A failed upload therefore leaves no journal row for the new set.

10. **app → provider-gdrive** — The same rebuild as password unlock: `begin_rebuild` finds a decrypting snapshot and rebinds credentials, `download_rebuild` replays the change records from the snapshot revision plus one, and `prepare_rebuild` replaces the local projection in one transaction.

11. **app → provider-gdrive** — `delete_envelopes_except` deletes every Key Envelope below the new revision from the Master account. The old password no longer finds an envelope there. A mirrored old envelope on the Backup account stays until a later mirror run removes it.

12. **app → protocol → ui-nsh** — The rebuild ends in `publish_rebuilt`, which broadcasts `VaultUnlocked`, `RecoveryStatusChanged` and `SyncStateChanged`. After the envelope deletion the core sets `copies_present` to 5, broadcasts `RecoveryStatusChanged` again, and returns `CommandResult::VaultUnlocked { method: UnlockMethod::RecoveryKey, recovery_keys: Some(..) }`. The UI opens the workspace; this client does not display the returned keys.

13. **ui-nsh → app** — A client can send `Command::ConfirmRecoveryKeysSaved` (the CLI has `confirm-recovery-keys`, and the desktop sends it from Settings after saving keys). The core checks that every new lookup id still has a copy, deletes the copies named by the previous lookup list, stores the new list, and journals `user_confirmed`, `old_copies_deleted` and `done`. It recounts the copies, marks the set acknowledged and emits `RecoveryStatusChanged`. The desktop drops the keys returned by recovery unlock, so it does not confirm this set from this flow.

One-time use is enforced by deletion, not by cryptography. The used copy stays on the provider until confirmation, so the same key opens the vault again before that step. After confirmation, when this device stored the old lookup list, the Master account has no object for that lookup and the command fails with `app.recovery.copy_missing`.

The deletion uses the previous lookup list stored in this device's database. A device that never stored the old list has nothing to delete at confirmation, so the used key still opens the vault. A mirrored copy on the Backup account is removed only by a later mirror run, so a device that does not know the vault id can still find it until then.

```mermaid
flowchart TD
    A["Parse key; derive lookup id"] --> B["Search Recovery objects on candidate accounts"]
    B --> C["open_recovery_copy; first that opens yields keys"]
    C --> D["Verify recovered keys against snapshots"]
    D --> E["Select envelope; seal at revision + 1"]
    E --> F["publish_envelope; winner check"]
    F --> G["Generate and upload five new copies"]
    G --> H["Journal generated, new_copies_uploaded"]
    H --> I["Rebuild projection from snapshot and records"]
    I --> J["Delete older envelopes; VaultUnlocked"]
    J --> K["ConfirmRecoveryKeysSaved: delete old copies; journal done"]
```

## Sequence diagram

It shows a recovery unlock, the wrong-key, missing-copy and stale-copy failures, and the confirmation that deletes the used copy.

```mermaid
sequenceDiagram
    participant U as User
    participant UI as ui-cli
    participant A as app
    participant C as crypto
    participant P as provider
    participant D as db
    U->>UI: recovery key and new password
    UI->>A: Command::UnlockWithRecoveryKey
    A->>C: parse key, derive lookup id
    A->>P: find recovery copy by lookup id
    alt key text invalid, no copy, copy will not open, or keys do not verify
        A-->>UI: Failed app.recovery.invalid_key / copy_missing / copy_stale
    else copy opens and keys are current
        A->>P: publish envelope at revision plus one
        A->>P: upload five new copies
        A->>D: replace projection in one transaction
        A->>P: delete older envelopes
        A-->>UI: VaultUnlocked with five new keys
        Note over UI,A: a client that kept the keys may confirm
        UI->>A: Command::ConfirmRecoveryKeysSaved
        A->>P: delete previous copies
        A-->>UI: RecoveryKeysConfirmed
    end
```

## Failure paths

| Failure | Core result | User sees |
| --- | --- | --- |
| Empty key or new password | No request sent | Inline message `Recovery key and new password are required` |
| A client submits the command with an empty new password | `app.vault.password_required` | The kind hint with the code; no copy is read and no envelope is written |
| Key text has a bad length, symbol, version or checksum | `app.recovery.invalid_key` | "That recovery key is not valid." in the error banner |
| No copy object for the lookup id | `app.recovery.copy_missing` | "A recovery key copy is missing." |
| Copies exist but none opens | `app.recovery.invalid_key` | Same message |
| The Recovery or Vault folder cannot be listed | `provider.*` | Alert on the form; the account search stops at that error |
| Recovered keys do not decrypt a snapshot, or a key version is missing | `app.recovery.copy_stale` | "Those recovery keys are out of date. Generate a new set." |
| No `envelope-*` object exists | `app.vault.not_found` | The error banner |
| Vault id is known but no Master account record exists | `app.account.master_missing` | Alert on the form |
| Another device publishes a newer envelope first | `app.envelope.conflict` | `Another change conflicted with this action.` |
| Uploading a new recovery copy fails | `provider.*` | Alert; the journal row for the new set stays at `generated`, confirmation is refused with `app.operation.not_found`, and the old set still works. The new envelope is already published, so the new password works. |
| The rebuild fails | `db.*`, `crypto.*`, `vault.*` or `app.account.not_found` | Alert. The new envelope and copies already exist, so the new password works and the old envelopes remain |
| Deleting older envelopes fails | `provider.*` | The command fails after `VaultUnlocked` was broadcast. The workspace is already open; the request is marked Failed in the operation list |
| A new copy disappears before confirmation | `app.recovery.copy_missing` | The confirmation does not complete; the pending set stays |
| Deleting a previous copy fails | `provider.*` | The confirmation does not complete; the stored lookup list is unchanged, so a retry repeats the remaining deletes |
| No pending set | Success | The confirmation is a no-op and reports `RecoveryKeysConfirmed` |
| The journal is not at `new_copies_uploaded` | `app.operation.not_found` | The confirmation does not complete |
| The same key is used after confirmation, with no copy left | `app.recovery.copy_missing` | The same message |
| The same key is used before confirmation | Success | No immediate effect; a later unlock with the same key still works and creates another new set |

A failed upload is the designed rollback point. The journal row for the new set is written before the first copy upload and stays at `generated`, so `ConfirmRecoveryKeysSaved` refuses to delete the old copies, and the previous keys keep working. This is pinned by `a_failed_recovery_upload_keeps_the_old_set_usable` and `a_failed_recovery_unlock_upload_leaves_the_journal_for_rollback`.

A failure after the envelope is published changes the password even though the command reported failure. The user can go back and unlock with the new password. The new recovery keys were not delivered, but the old copies were not deleted yet.

```mermaid
flowchart TD
    A["Recovery unlock failure"] --> B{"Stage"}
    B -->|"key text or no copy"| C["app.recovery.invalid_key or copy_missing"]
    B -->|"keys do not verify"| D["app.recovery.copy_stale"]
    B -->|"envelope publish"| E["app.envelope.conflict; upload discarded"]
    B -->|"new copy upload"| F["provider.*; no journal; old set usable; new password works"]
    B -->|"rebuild"| G["db, crypto or vault error; new envelope and copies exist"]
    B -->|"older envelope delete"| H["provider.*; workspace already open"]
    B -->|"confirmation"| I["copy_missing or app.operation.not_found; pending set stays"]
```

## Links

- Concepts: [Recovery keys](../concepts/recovery-keys.md), [Key hierarchy](../concepts/key-hierarchy.md), [Vault lifecycle](../concepts/vault-lifecycle.md), [Master Vault](../concepts/master-vault.md), [Operation journals](../concepts/operation-journals.md), [UI and core message bus](../concepts/ui-bus.md), [Error model](../concepts/error-model.md).
- Crates: [ui-nsh](../crates/ui-nsh.md), [protocol](../crates/protocol.md), [app](../crates/app.md), [crypto](../crates/crypto.md), [provider-gdrive](../crates/provider-gdrive.md), [sync](../crates/sync.md), [vault](../crates/vault.md), [db](../crates/db.md), [credstore](../crates/credstore.md).
- Architecture: [Architecture](../architecture.md), [Runtime](../runtime.md), [Data layout](../data-layout.md), [Glossary](../glossary.md).
- Rustdoc: [`RecoveryKey`](../api/crypto/struct.RecoveryKey.html), [`derive_recovery_lookup`](../api/crypto/fn.derive_recovery_lookup.html), [`open_recovery_copy`](../api/crypto/fn.open_recovery_copy.html), [`seal_recovery_copy`](../api/crypto/fn.seal_recovery_copy.html), [`seal_envelope`](../api/crypto/fn.seal_envelope.html), [`RecoveryReplacementJournal`](../api/crypto/struct.RecoveryReplacementJournal.html), [`RecoveryKeySet`](../api/protocol/struct.RecoveryKeySet.html), [`RecoveryStatusChanged`](../api/protocol/struct.RecoveryStatusChanged.html), [`CommandResult`](../api/protocol/enum.CommandResult.html), [`UnlockMethod`](../api/protocol/enum.UnlockMethod.html), [`Database`](../api/db/struct.Database.html).

Pinned by `a_used_recovery_key_cannot_open_the_vault_again`, `a_regenerated_set_invalidates_the_previous_recovery_keys`, `a_failed_recovery_upload_keeps_the_old_set_usable`, `a_stale_recovery_copy_is_refused_before_the_envelope_changes` and `recovery_keys_are_returned_once_and_open_the_vault`.

# Vault Key rotation

## Trigger

The user unlocks the vault, opens Settings, and enters the current password to rotate the vault key.

`ui-nsh` rejects an empty password locally. Otherwise it sends `Command::RotateVaultKey { password }` over the bus.

Rotation is the only operation that issues a new Vault Key version. It re-encrypts snapshots and change records under that version. It does not rotate the File Key.

```mermaid
flowchart TD
    A["Settings: rotate vault key"] --> B{"Password empty?"}
    B -->|"yes"| C["Local rejection; no command"]
    B -->|"no"| D["Command::RotateVaultKey"]
    D --> E["Issue a new Vault Key version"]
    E --> F["Re-encrypt snapshots and change records"]
    F --> G["File Key unchanged"]
```

## Steps

1. **ui-nsh** — Settings builds the `SecretString` and submits `Command::RotateVaultKey` (`crates/ui-nsh/src/components/settings/vault_key.rs`). The control is disabled while the request runs. A success can open a dialog with the new recovery keys.

2. **app** — `commands::execute` runs the rotation in phases: `vault_flow::rotate_search`, `rotate_discover`, `rotate_prepare`, `rotate_run` and `rotate_finish`, which call `vault_rotation::rotation_search`, `rotation_discover`, `rotation_prepare`, `rotation_run` and `rotation_finish`. `rotation_prepare` refuses while another rotation holds `rotation_in_progress` (`app.operation.in_progress`). The vault must be unlocked, otherwise `app.vault.locked`. With no resume string, `rotation_step(None)` returns step 0. Only the resume path calls `rotate_inner`.

3. **app → db** — nothing is written before the password is checked. The device-local recovery acknowledgment flag is cleared for this vault in the final phase, because a new recovery set is issued.

4. **sync → crypto** — `load_store` resolves the Master account. The flow lists the envelopes, calls `sync::select_envelope`, downloads the newest, and opens it with `crypto::open_envelope(password)`. A wrong password returns `app.vault.invalid_password`. From the opened keys it reads the highest Vault Key version and the current envelope revision.

5. **sync** — at step 0 calls `sync::rotation_guard(state, device_id, false)`. A pending vault op started by another device returns `sync.rotation.other_device_pending`. The flow persists the journal state string `started`, then commits `PendingOpSet { summary }` and `RotationStarted { scope: VaultKey, device_id }` as one change record. Every device that applies that record sees an open rotation. An already-open rotation is rejected with `vault.replay.rotation_open`; a paused sync returns `app.sync.paused`. Because the journal row is written first, those two commit failures leave a pending row at `started`.

6. **crypto → provider** — the new version is the highest existing Vault Key version plus one; an overflow returns `app.error.code_invalid`. A new 32-byte key is generated. The dual `EnvelopeKeys` holds the old and new Vault Keys plus the File Keys copied unchanged. `seal_envelope(password, current_envelope_revision + 1, dual)` produces `envelope-<rev+1>`, which is uploaded. The journal state becomes `dual_key_envelope_uploaded`; the dual key list is saved to the keyring only in the final phase.

7. **app → vault / sync / crypto** — `converge_rotation_snapshot` writes a snapshot at the live vault revision with `vault_key_version` set to the new version. It lists change records above that revision, applies them in contiguous order, and rewrites the snapshot after each batch. A revision gap returns `app.sync.paused`. A record whose header names a key version missing from the saved key list returns `app.sync.stale_key`. The loop repeats up to `MAX_ROTATION_CONVERGENCE = 8` times; a record still newer than the snapshot then returns `app.sync.paused`.

8. **provider-gdrive** — deletes every snapshot at or below the new live revision except the one just written, and every change record at or below that revision. The journal passes through `new_snapshot_written` and `old_key_objects_removed`.

9. **crypto → provider** — seals a single-key envelope at `dual_revision + 1`. It holds only the new Vault Key and the same File Key list. It is uploaded, and the journal state becomes `single_key_envelope_uploaded`.

10. **app → sync** — after a final conflict check, it deletes every envelope below the single-key revision, applies the records gathered during convergence, and commits `PendingOpCleared { op_id }` and `RotationFinished { scope: VaultKey }` in one change record. It journals `rotation_finished`. A session whose envelope revision or vault revision moved during the rotation discards the single-key upload, rolls the rotation back and returns `app.envelope.conflict`.

11. **app → provider / db** — runs `prune_stale_recovery`, which deletes recovery objects whose lookup is not in the still-stored list. It generates five new recovery keys, seals one copy each under the single key list, and uploads them; this happens before the final journal writes. It then stores the new lookup list and journals `recovery_set_replaced` and `done`, which marks the row applied.

12. **app → protocol → ui-nsh** — saves the dual and then the single key list, sets `session.envelope_revision`, clears the recovery acknowledgment flag, marks the Backup mirror due, sets recovery copies present to 5, and broadcasts `RecoveryStatusChanged { copies_present: 5, copies_total: 5 }` and `SyncStateChanged` with `SyncState::Idle`. The terminal event is `RequestEvent::Completed(CommandResult::VaultKeyRotated { key_version, envelope_revision, recovery_keys })`. The UI shows `Vault key rotation started` and the five new keys.

The File Keys are not rotated. The same File Key list is copied byte for byte into the dual and the single envelope. Existing and future file parts derive their content keys from that same File Key; only snapshots and change records move to the new Vault Key version.

The persisted journal moves through `started`, `dual_key_envelope_uploaded`, `new_snapshot_written`, `old_key_objects_removed`, `single_key_envelope_uploaded`, `rotation_finished`, `recovery_set_replaced` and `done`. `rotation_step` maps each string to a step number, and a resume skips every phase at or below it.

On a vault created at Vault Key version 1 and envelope revision 1, the first rotation returns key version 2 and envelope revision 3: revision 2 is the dual envelope and revision 3 is the single-key envelope. The second rotation returns key version 3. The app test `vault_key_rotation_advances_the_key_and_envelope_versions` pins the first result.

```mermaid
flowchart TD
    A["started"] --> B["dual_key_envelope_uploaded"]
    B --> C["Write snapshot at the live revision"]
    C --> D{"Records above the snapshot?"}
    D -->|"yes, at most 8 rounds"| E["Apply the batch and rewrite the snapshot"]
    E --> D
    D -->|"still newer after 8"| X["app.sync.paused"]
    D -->|"no"| F["new_snapshot_written"]
    F --> G["old_key_objects_removed"]
    G --> H["single_key_envelope_uploaded"]
    H --> I["rotation_finished"]
    I --> J["recovery_set_replaced"]
    J --> K["done"]
```

## Sequence diagram

This shows the journaled phase order, a concurrent rotation on another device, a missing key version during convergence, and the manual resume path after a crash.

```mermaid
sequenceDiagram
    autonumber
    actor U as User
    participant UI as ui-cli
    participant A as app
    participant C as crypto
    participant S as sync
    participant D as db
    participant G as provider-gdrive

    U->>UI: password
    UI->>A: Command::RotateVaultKey
    A->>C: open_envelope(password)
    alt wrong password
        C-->>A: Aead error
        A-->>UI: app.vault.invalid_password
    else password opens
        A->>S: rotation_guard, then RotationStarted
        alt another device holds a pending op
            S-->>A: sync.rotation.other_device_pending
            A-->>UI: failed
        else guard passes
            A->>C: seal dual-key envelope
            A->>G: upload dual, rewrite snapshot (max 8 rounds)
            alt a record needs a missing key version
                S-->>A: app.sync.stale_key
            end
            A->>G: delete old objects, upload single-key envelope
            A->>G: prune stale copies, upload five recovery copies
            A->>S: RotationFinished
            A->>D: journal "done"
            A-->>UI: VaultKeyRotated
        end
    end
    alt process died with a pending journal
        UI->>A: UnifsApp::resume_rotation(password)
        A->>D: read persisted step and lookup ids
        Note over A: continues rotate_inner from that step
    end
```

## Failure paths

| Failure | Where it stops | Result and durable state | What the user sees |
| --- | --- | --- | --- |
| Vault is locked | `session_state` before step 0 | `app.vault.locked`; nothing written | Form failure: `Unlock the vault to continue.` |
| Current password is wrong | `open_envelope` | `app.vault.invalid_password`; no journal row and the recovery acknowledgment flag is unchanged | Inline error: `A vault was found, but that password is not correct.` |
| Another device's pending vault op is visible | `rotation_guard` at step 0 | `sync.rotation.other_device_pending`; no journal row | `Conflict with another change (sync.rotation.other_device_pending)` |
| The local vault state already has an open rotation | applying `RotationStarted` | `vault.replay.rotation_open`; the journal row stays pending at `started` | `Data integrity problem (vault.replay.rotation_open)` |
| Sync is paused | `commit_ops` | `app.sync.paused`; the journal row stays pending at `started` | `Sync is paused.` |
| Change-record gap during convergence | `apply_newer_rotation_records` | `app.sync.paused`; the journal is pending at the last completed phase | Same paused message |
| A record's key version is missing from the saved key list | `apply_newer_rotation_records` | `app.sync.stale_key`; dual envelope and new local keys may already be in place | `The vault key changed. Unlock again, then retry.` |
| Eight convergence rounds are not enough | `converge_rotation_snapshot` | `app.sync.paused`; journal pending | Same paused message |
| Vault Key version overflows | step 0 or a step-1 resume | `app.error.code_invalid`; no key work done | `The daemon returned an invalid error.` |
| An upload or delete fails | any provider phase | A `provider.*` code; the journal is pending at the last completed phase | The catalog message for that provider code |
| The session advanced during the rotation | final conflict check in `rotation_finish` | `app.envelope.conflict`; the single-key upload is discarded and the open rotation is rolled back when possible | `Another change conflicted with this action.` |
| A journal write fails | after any phase | A `db.*` code; completed phases are already durable | The catalog message for the database code |
| Process dies with a pending journal | any phase | A pending `vault_key_rotation` row and its lookup ids; no startup scan resumes it | Nothing automatic; recovery is the manual API call below |

`UnifsApp::resume_rotation(password)` reads the pending `vault_key_rotation` row and calls `vault_flow::rotate_resume`. That unlocks with the supplied password when the session is gone or the persisted step is past 3, then calls `rotate_inner` with the persisted state string and lookup ids. `rotate_inner` skips every phase at or below the persisted step and re-runs the rest. The same request id is reused. Clients do not call this method, so a normal build has no control for it.

An unknown state string maps to step 0. That cannot continue an already-open rotation: the fresh `RotationStarted` commit is rejected with `vault.replay.rotation_open`, and the journal row is rewritten to `started`.

From the moment the new snapshot replaces the old ones, the pre-rotation recovery copies can no longer pass the key-version check, because they lack the new Vault Key version. The new set is uploaded only in the last phase. A crash between those points leaves the password as the only working unlock path until a resume finishes. Once rotation completes, using an old recovery key returns `app.recovery.copy_stale`; the old copies may remain on the provider until the next rotation's prune.

Another device that still holds only the old key version cannot commit: `commit_ops` returns `app.sync.stale_key` before upload when the session key is older than the keyring, and `verify_commit` deletes the just-uploaded record when the newest snapshot names a key the device does not hold. Locking and unlocking loads the new key list. A device that observes another device's open rotation sets `SyncState::PausedForRotation` and stops applying and committing; when the rotation closes, the next poll clears the pause and emits `SyncState::Idle`.

The five new recovery keys are returned once in the result and shown in the Download recovery keys dialog. If it is closed, the Recovery keys section keeps a **Download recovery keys** button while the keys are still in memory; saving them to a file also sends `ConfirmRecoveryKeysSaved`. `AcknowledgeRecoveryKeys` only sets the device-local flag; it does not change a key or delete a copy. The rotation clears that flag again because it replaces the set. If the keys are lost before they are saved, generate a new set from Settings with `RegenerateRecoveryKeys`.

```mermaid
flowchart TD
    A["Rotation failure"] --> B{"Stage"}
    B -->|"locked"| C["app.vault.locked; nothing written"]
    B -->|"wrong password"| D["app.vault.invalid_password; no journal"]
    B -->|"other device pending"| E["sync.rotation.other_device_pending; no journal"]
    B -->|"RotationStarted commit"| F["rotation_open or sync.paused; journal at started"]
    B -->|"convergence"| G["sync.paused or stale_key; journal at last phase"]
    B -->|"provider upload or delete"| H["provider.*; journal at last phase"]
    B -->|"session advanced"| I["app.envelope.conflict; single-key upload discarded"]
    B -->|"journal write"| J["db.*; completed phases durable"]
    B -->|"process dies"| K["Pending row; manual resume only"]
```

## Links

- Concepts: [Vault Key rotation and password change](../concepts/vault-key-rotation.md), [Key hierarchy](../concepts/key-hierarchy.md), [Master Vault](../concepts/master-vault.md), [Recovery keys](../concepts/recovery-keys.md), [Operation journals](../concepts/operation-journals.md), [Sync protocol](../concepts/sync-protocol.md), [Error model](../concepts/error-model.md), [UI and core message bus](../concepts/ui-bus.md).
- Crates: [ui-nsh](../crates/ui-nsh.md), [app](../crates/app.md), [crypto](../crates/crypto.md), [sync](../crates/sync.md), [db](../crates/db.md), [vault](../crates/vault.md), [protocol](../crates/protocol.md), [provider-gdrive](../crates/provider-gdrive.md).
- Architecture: [Architecture](../architecture.md), [Runtime](../runtime.md), [Data layout](../data-layout.md), [Glossary](../glossary.md).
- Rustdoc: [`Command`](../api/protocol/enum.Command.html), [`CommandResult`](../api/protocol/enum.CommandResult.html), [`RotationJournal`](../api/crypto/struct.RotationJournal.html), [`RotationState`](../api/crypto/enum.RotationState.html), [`EnvelopeKeys`](../api/crypto/struct.EnvelopeKeys.html), [`VersionedKey`](../api/crypto/struct.VersionedKey.html), [`rotation_guard`](../api/sync/fn.rotation_guard.html), [`RotationPhase`](../api/sync/enum.RotationPhase.html), [`KeyVersion`](../api/types/struct.KeyVersion.html), [`RotationScope`](../api/types/enum.RotationScope.html), [`EnvelopeObjectName`](../api/vault/struct.EnvelopeObjectName.html), [`RecoveryStatusChanged`](../api/protocol/struct.RecoveryStatusChanged.html), [`SyncState`](../api/protocol/enum.SyncState.html), [`JournalKind`](../api/db/enum.JournalKind.html), [`UnifsApp`](../api/app/struct.UnifsApp.html).

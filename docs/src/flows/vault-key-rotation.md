# Vault Key rotation

## Trigger

The user unlocks the vault, opens **Security → Rotate vault key**, and enters the current password. The form shows a warning about re-encrypting local metadata, deleting old-key objects, and leaving File Keys unchanged.

`ui-gpui` rejects an empty password locally. Otherwise Submit sends `Command::RotateVaultKey { password }` over the bus.

Rotation is the only operation that issues a new Vault Key version. It re-encrypts snapshots and change records under that version. It does not rotate the File Key.

## Steps

1. **ui-gpui** — `submit_security` in `shell/security_view.rs` builds the `SecretString` and the `protocol::Command`; `shell::commands::submit` passes it to `Bus::submit`, which obtains the request id and builds the `CommandEnvelope`. It records the request id against the form generation and disables Submit while the request runs. A success closes the form and opens the new recovery keys as an acknowledgment dialog.

2. **app** — `commands::execute` routes to `vault_flow::rotate`, then `vault_rotation::rotate_inner(state, request_id, password, None, &[])`. The vault must be unlocked, otherwise `app.vault.locked`. With no resume string, `rotation_step(None)` returns step 0.

3. **app → db** — sets the device-local recovery acknowledgment flag to false for this vault. This happens before the password is checked, so a failed attempt can still clear the flag.

4. **sync → crypto** — `load_store` resolves the Master account. The flow lists the envelopes, calls `sync::select_envelope`, downloads the newest, and opens it with `crypto::open_envelope(password)`. A wrong password returns `app.vault.invalid_password`. From the opened keys it reads the highest Vault Key version and the current envelope revision.

5. **sync** — at step 0 calls `sync::rotation_guard(state, device_id, false)`. A pending vault op started by another device returns `sync.rotation.other_device_pending`. The flow then commits `PendingOpSet { summary }` and `RotationStarted { scope: VaultKey, device_id }` as one change record. Every device that applies that record sees an open rotation. An already-open rotation is rejected with `vault.replay.rotation_open`; a paused sync returns `app.sync.paused`. On success the journal state string is `started`.

6. **crypto → provider** — the new version is the highest existing Vault Key version plus one; an overflow returns `app.error.code_invalid`. A new 32-byte key is generated. The dual `EnvelopeKeys` holds the old and new Vault Keys plus the File Keys copied unchanged. `seal_envelope(password, current_envelope_revision + 1, dual)` produces `envelope-<rev+1>`, which is uploaded. Both Vault Key versions are saved locally, and the journal state becomes `dual_key_envelope_uploaded`.

7. **app → vault / sync / crypto** — `converge_rotation_snapshot` writes a snapshot at the live vault revision with `vault_key_version` set to the new version. It lists change records above that revision, applies them in contiguous order, and rewrites the snapshot after each batch. A revision gap returns `app.sync.paused`. A record whose header names a key version missing from the saved key list returns `app.sync.stale_key`. The loop repeats up to `MAX_ROTATION_CONVERGENCE = 8` times; a record still newer than the snapshot then returns `app.sync.paused`.

8. **provider-gdrive** — deletes every snapshot except the one just written, and every change record at or below the new live revision. The journal passes through `new_snapshot_written` and `old_key_objects_removed`.

9. **crypto → provider** — seals a single-key envelope at `dual_revision + 1`. It holds only the new Vault Key and the same File Key list. It is uploaded, and the journal state becomes `single_key_envelope_uploaded`.

10. **app → sync** — commits `PendingOpCleared { op_id }` and `RotationFinished { scope: VaultKey }` in one change record, applies them, and journals `rotation_finished`. The flow then deletes every envelope whose revision is not the single-key revision.

11. **app → provider / db** — runs `prune_stale_recovery`, which deletes recovery objects whose lookup is not in the still-stored list. It generates five new recovery keys, seals one copy each under the single key list, uploads them, and replaces the stored lookup list. The journal passes through `recovery_set_replaced` and ends at `done`, which marks the row applied.

12. **app → protocol → ui-gpui** — saves the single key list, sets `session.envelope_revision`, mirrors to the Backup account best-effort, sets recovery copies present to 5, and broadcasts `RecoveryStatusChanged { copies_present: 5, copies_total: 5 }` and `SyncStateChanged` with `SyncState::Idle`. The terminal event is `RequestEvent::Completed(CommandResult::VaultKeyRotated { key_version, envelope_revision, recovery_keys })`. The UI shows `Vault key rotated.` and the five new keys.

The File Keys are not rotated. The same File Key list is copied byte for byte into the dual and the single envelope. Existing and future file parts derive their content keys from that same File Key; only snapshots and change records move to the new Vault Key version.

On a vault created at Vault Key version 1 and envelope revision 1, the first rotation returns key version 2 and envelope revision 3: revision 2 is the dual envelope and revision 3 is the single-key envelope. The second rotation returns key version 3. The app test `vault_key_rotation_advances_the_key_and_envelope_versions` pins the first result.

## Sequence diagram

This shows the journaled phase order, a concurrent rotation on another device, a missing key version during convergence, and the manual resume path after a crash.

```mermaid
sequenceDiagram
    autonumber
    actor U as User
    participant UI as ui-gpui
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
            A->>S: RotationFinished
            A->>G: upload five recovery copies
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
| Vault is locked | `session_state` before step 0 | `app.vault.locked`; nothing written | Form failure: `Unlock the vault first.` |
| Current password is wrong | `open_envelope` | `app.vault.invalid_password`; no journal row, but the recovery acknowledgment flag was already cleared | Inline error: `That password is not correct.` |
| Another device's pending vault op is visible | `rotation_guard` at step 0 | `sync.rotation.other_device_pending`; no journal row | `Synchronization could not finish. Check your connection and try again.` |
| The local vault state already has an open rotation | applying `RotationStarted` | `vault.replay.rotation_open`; no journal row | `The vault data could not be read safely. Try again, or restore from a recovery key.` |
| Sync is paused | `commit_ops` | `app.sync.paused`; no journal row | `Synchronization is paused while the vault key rotates.` |
| Change-record gap during convergence | `apply_newer_rotation_records` | `app.sync.paused`; the journal is pending at the last completed phase | Same paused message |
| A record's key version is missing from the saved key list | `apply_newer_rotation_records` | `app.sync.stale_key`; dual envelope and new local keys may already be in place | `This session uses an older vault key. Lock and unlock the vault, then try again.` |
| Eight convergence rounds are not enough | `converge_rotation_snapshot` | `app.sync.paused`; journal pending | Same paused message |
| Vault Key version overflows | step 0 or a step-1 resume | `app.error.code_invalid`; no key work done | `The app could not report this failure. Restart the app.` |
| An upload or delete fails | any provider phase | A `provider.*` code; the journal is pending at the last completed phase | The catalog message for that provider code |
| A journal write fails | after any phase | A `db.*` code; completed phases are already durable | `The local index could not be read or updated. Restart the app.` |
| Process dies with a pending journal | any phase | A pending `vault_key_rotation` row and its lookup ids; no startup scan resumes it | Nothing automatic; recovery is the manual API call below |

`UnifsApp::resume_rotation(password)` reads the pending `vault_key_rotation` row. It unlocks with the supplied password if the session is gone, then calls `rotate_resume` with the persisted state string and lookup ids. `rotate_inner` skips every phase at or below the persisted step and re-runs the rest. The same request id is reused. The desktop and GPUI layers do not call this method, so a normal build has no control for it.

An unknown state string maps to step 0. That cannot continue an already-open rotation: the fresh `RotationStarted` commit is rejected with `vault.replay.rotation_open`. If the journal row was never written after `RotationStarted` succeeded, the same dead end exists: the vault is open for rotation and no local journal records it.

From the moment the new snapshot replaces the old ones, the pre-rotation recovery copies can no longer pass the key-version check, because they lack the new Vault Key version. The new set is uploaded only in the last phase. A crash between those points leaves the password as the only working unlock path until a resume finishes. Once rotation completes, using an old recovery key returns `app.recovery.copy_stale`; the old copies may remain on the provider until the next rotation's prune.

Another device that still holds only the old key version cannot commit: the check inside `commit_ops` returns `app.sync.stale_key` and deletes the record it just uploaded. Locking and unlocking loads the new key list. A device that observes another device's open rotation sets `SyncState::PausedForRotation` and stops applying and committing; when the rotation closes, the next poll clears the pause and emits `SyncState::Idle`.

The five new recovery keys are returned once in the result and displayed in an acknowledgment dialog. While they are unsaved, the Security page keeps a **Show recovery keys** button that reopens the dialog. `AcknowledgeRecoveryKeys` only sets the device-local flag and drops the in-memory copies; it does not change a key. If the keys are lost before they are saved, generate a new set from Security with `RegenerateRecoveryKeys`.

## Links

- Concepts: [Vault Key rotation and password change](../concepts/vault-key-rotation.md), [Key hierarchy](../concepts/key-hierarchy.md), [Master Vault](../concepts/master-vault.md), [Recovery keys](../concepts/recovery-keys.md), [Operation journals](../concepts/operation-journals.md), [Sync protocol](../concepts/sync-protocol.md), [Error model](../concepts/error-model.md), [UI and core message bus](../concepts/ui-bus.md).
- Crates: [ui-gpui](../crates/ui-gpui.md), [app](../crates/app.md), [crypto](../crates/crypto.md), [sync](../crates/sync.md), [db](../crates/db.md), [vault](../crates/vault.md), [protocol](../crates/protocol.md), [provider-gdrive](../crates/provider-gdrive.md).
- Architecture: [Architecture](../architecture.md), [Runtime](../runtime.md), [Data layout](../data-layout.md), [Glossary](../glossary.md).
- Rustdoc: [`Command`](../api/protocol/enum.Command.html), [`CommandResult`](../api/protocol/enum.CommandResult.html), [`RotationJournal`](../api/crypto/struct.RotationJournal.html), [`RotationState`](../api/crypto/enum.RotationState.html), [`EnvelopeKeys`](../api/crypto/struct.EnvelopeKeys.html), [`VersionedKey`](../api/crypto/struct.VersionedKey.html), [`rotation_guard`](../api/sync/fn.rotation_guard.html), [`RotationPhase`](../api/sync/enum.RotationPhase.html), [`KeyVersion`](../api/types/struct.KeyVersion.html), [`RotationScope`](../api/types/enum.RotationScope.html), [`EnvelopeObjectName`](../api/vault/struct.EnvelopeObjectName.html), [`RecoveryStatusChanged`](../api/protocol/struct.RecoveryStatusChanged.html), [`SyncState`](../api/protocol/enum.SyncState.html), [`JournalKind`](../api/db/enum.JournalKind.html), [`UnifsApp`](../api/app/struct.UnifsApp.html).

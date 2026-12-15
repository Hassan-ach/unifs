# Vault Key rotation and password change

## What it is

Unifs has three separate key-management operations. Vault Key rotation issues a new Vault Key version, re-seals the Key Envelope and replaces the recovery set. Password change re-seals the same keys under a new password. Recovery-set regeneration keeps the keys and the envelope and replaces only the five recovery copies. Each operation changes several provider objects, so each one is journaled and has a resume or rollback path.

## Why the project uses it

- A password change should not re-encrypt file data. The password only wraps the Key Envelope, so a change touches one small object.
- A Vault Key should be replaceable without touching files. Rotation changes which key protects new snapshots and change records, not how files are encrypted.
- Recovery keys can be exposed or lost independently of the password. Regeneration replaces them without changing the vault keys.
- Each operation performs several dependent uploads and deletes. A crash between them must not leave the vault without a usable envelope, snapshot or recovery set.
- Other devices must see that a rotation is open and pause before they write objects under an old key.

## How it works in Unifs

The diagram shows the journal states of a Vault Key rotation with its two envelope revisions and, on a separate branch, the single envelope written by a password change.

```mermaid
flowchart TD
    PWD["ChangePassword"] --> PWENV["new Key Envelope<br/>revision + 1<br/>same keys"]
    ROT["RotateVaultKey"] --> S1["started"]
    S1 --> S2["dual_key_envelope_uploaded<br/>Vault Key vN and vN+1"]
    S2 --> S3["new_snapshot_written<br/>snapshot under vN+1"]
    S3 --> S4["old_key_objects_removed"]
    S4 --> S5["single_key_envelope_uploaded<br/>Vault Key vN+1 only"]
    S5 --> S6["rotation_finished"]
    S6 --> S7["recovery_set_replaced"]
    S7 --> DONE["done<br/>new key version active"]
```

### What each operation changes

| Operation | Command | Key Envelope | Vault Key | File Key | Recovery set | Journal kind |
| --- | --- | --- | --- | --- | --- | --- |
| Password change | `ChangePassword` | New revision, same keys, new password | Unchanged | Unchanged | Unchanged | `password_change` |
| Vault Key rotation | `RotateVaultKey` | Two new revisions: dual key, then single key | New version | Unchanged | Replaced | `vault_key_rotation` |
| Recovery-set regeneration | `RegenerateRecoveryKeys` | Unchanged | Unchanged | Unchanged | Replaced | `recovery_set_replacement` |
| Unlock with a recovery key | `UnlockWithRecoveryKey` | New revision, same keys, new password | Unchanged | Unchanged | Replaced | `recovery_set_replacement` |

Recovery unlock is described in [Recovery keys](recovery-keys.md). The rest of this page covers the first three rows.

### Vault Key rotation

`rotate_inner` requires an unlocked session and the current password. It opens the newest Key Envelope before changing anything; an authentication failure stops with `app.vault.invalid_password`.

The operation is a state machine keyed by one persisted string. The string is stored in the `journal` table under the `vault_key_rotation` kind.

| Journal state | Step | Work completed |
| --- | --- | --- |
| `started` | 1 | Pending op committed; `RotationStarted` applied to the vault |
| `dual_key_envelope_uploaded` | 2 | Dual-key envelope uploaded and saved |
| `new_snapshot_written` | 3 | Snapshot written under the new key version |
| `old_key_objects_removed` | 4 | Other snapshots and change records at or below the revision deleted |
| `single_key_envelope_uploaded` | 5 | Single-key envelope uploaded |
| `rotation_finished` | 6 | Pending op cleared; `RotationFinished` applied |
| `recovery_set_replaced` | 7 | New recovery copies uploaded and lookup ids stored |
| `done` | applied | Journal marked applied |

A resume skips every phase whose threshold is below the persisted step and re-runs the rest. `rotation_step` maps the strings to steps and maps an unknown string to 0.

The phases:

1. Mark the recovery set unacknowledged for this device before the first prune or upload.
2. At step 0, check `sync::rotation_guard`. It fails if any pending vault op was started by another device. Commit `PendingOpSet` and `RotationStarted { scope: VaultKey }`, then journal `started`.
3. Up to step 1, set the new version to the highest existing Vault Key version plus one and generate a new 32-byte key. Seal a dual-key envelope at the current envelope revision plus one, containing both the old and new Vault Keys and the unchanged File Key list. Save both keys and journal `dual_key_envelope_uploaded`.
4. Up to step 3, write a snapshot at the current vault revision, encrypted with the new key version. Apply any change records newer than the local revision, then rewrite the snapshot. Repeat until no newer record remains, at most `MAX_ROTATION_CONVERGENCE` = 8 rounds. A revision gap stops with `app.sync.paused`; a record whose key version is missing stops with `app.sync.stale_key`. Journal `new_snapshot_written`, delete every other snapshot and every change record at or below the new revision, then journal `old_key_objects_removed`.
5. Up to step 4, seal a single-key envelope at the next revision, holding only the new Vault Key and the same File Key list. Journal `single_key_envelope_uploaded`.
6. Up to step 5, commit `PendingOpCleared` and `RotationFinished { scope: VaultKey }`, then journal `rotation_finished`.
7. Delete every envelope except the single-key envelope.
8. Up to step 6, run `prune_stale_recovery` to delete recovery objects that are not in the stored lookup list.
9. Generate five new recovery keys, seal one copy each under the single key list, upload them, replace the stored lookup list, then journal `recovery_set_replaced` and `done`.
10. Save the single key list, mirror to the backup account, set recovery copies present to 5, emit `RecoveryStatusChanged` and `SyncStateChanged`, and return `VaultKeyRotated { key_version, envelope_revision, recovery_keys }`.

The UI shows the new recovery keys as an acknowledgment dialog. `AcknowledgeRecoveryKeys` sets the device-local acknowledgment flag; it does not change any key.

On other devices, a pending rotation opened by another device is observed during sync. Sync enters `PausedForRotation`, and a commit attempt returns `app.sync.paused`. A session that holds only the old key version cannot decrypt objects sealed with the new one and reports `app.sync.stale_key`; locking and unlocking with the password loads the new key list.

### Password change

`vault_recovery::change_password` requires an unlocked session and both the current and new password.

1. List the newest Key Envelope and open it with the current password. An authentication failure returns `app.vault.invalid_password` before any write.
2. Journal `started`.
3. Try up to three times: re-list the newest envelope, open it, seal the same key lists under the new password at the next envelope revision, and publish. If the published envelope is no longer the newest, the attempt gets `app.envelope.conflict` and starts again from the newest envelope.
4. On success, journal `new_envelope_uploaded`, delete the other envelopes, update the session envelope revision, save the key blob, update sync state, journal `done`, and return `PasswordChanged { envelope_revision }`.

No key is generated, removed or re-versioned. The Vault Key and File Key lists stay the same. The new envelope gets a new salt, nonce and revision, and uses the Argon2 policy from the current configuration.

### Recovery-set regeneration

`regenerate_recovery` requires an unlocked session and refuses while a `recovery_set_replacement` journal is pending, with `app.operation.in_progress`. It opens the newest envelope with the password to authorize the change.

1. Generate five new recovery keys and derive their lookup ids.
2. Journal `generated` with the new and previous lookup ids.
3. Upload one recovery copy per new key.
4. Journal `new_copies_uploaded`, save the unchanged key list, and return `RecoveryKeysRegenerated { keys }`.

Nothing is uploaded over the Key Envelope and the envelope revision does not change. The previous copies stay valid until the user confirms the new set with `ConfirmRecoveryKeysSaved`; confirmation deletes them. `UnifsApp::rollback_recovery_replacement` deletes the new copies and marks the journal failed. [Recovery keys](recovery-keys.md) describes confirmation and rollback in full.

### Resuming after a crash

| Operation | Entry point | Behaviour |
| --- | --- | --- |
| Vault Key rotation | `UnifsApp::resume_rotation(password)` | Reads the pending `vault_key_rotation` journal, unlocks first if the session is gone, and continues `rotate_inner` from the persisted state string and lookup ids |
| Password change | `UnifsApp::resume_password_change(current, new)` | Reads the pending `password_change` journal and re-runs the password-change flow with the stored request id |
| Recovery-set replacement | `UnifsApp::rollback_recovery_replacement()` or `ConfirmRecoveryKeysSaved` | Deletes the new copies, or completes the replacement |

`resume_password_change` does not use the persisted journal state. It re-reads the newest envelope, so the caller must supply the password that currently opens it. After a crash that already published the new envelope, that is the new password, not the old one.

The desktop app and the GPUI layer do not call the resume methods. They are public on `UnifsApp` and covered by the app tests. [Operation journals](operation-journals.md) covers the general journal model.

## Where it lives in the code

| Concern | Location |
| --- | --- |
| Rotation phases and step map | [`crates/app/src/vault_rotation/rotate.rs`](../crates/app.md) |
| Password change, regeneration, confirmation | [`crates/app/src/vault_recovery/`](../crates/app.md) |
| Command routing and resume entry points | [`crates/app/src/vault_flow.rs`](../crates/app.md), [`crates/app/src/builder/app.rs`](../crates/app.md) |
| Rotation guard and rotation phase | [`crates/sync/src/rotation.rs`](../crates/sync.md) |
| Pure journal state machines | [`crates/crypto/src/journal.rs`](../crates/crypto.md) |
| `PendingOpSet`, `RotationStarted`, `RotationFinished` | [`crates/types/src/vault_op.rs`](../crates/types.md) |
| Journal table and state values | [`crates/db/src/model.rs`](../crates/db.md) |
| Key journal payload encoding | [`crates/app/src/journal_codec/key.rs`](../crates/app.md) |
| Command and result types | [`crates/protocol/src/command.rs`](../crates/protocol.md), [`crates/protocol/src/result.rs`](../crates/protocol.md) |
| Security dialog and command submission | [`crates/ui-gpui/src/shell/commands.rs`](../crates/ui-cli.md) |

Rustdoc: [`RotationJournal`](../api/crypto/struct.RotationJournal.html), [`PasswordChangeJournal`](../api/crypto/struct.PasswordChangeJournal.html), [`RecoveryReplacementJournal`](../api/crypto/struct.RecoveryReplacementJournal.html), [`rotation_guard`](../api/sync/fn.rotation_guard.html), [`RotationPhase`](../api/sync/enum.RotationPhase.html), [`JournalKind`](../api/db/enum.JournalKind.html), [`UnifsApp`](../api/app/struct.UnifsApp.html), [`KeyVersion`](../api/types/struct.KeyVersion.html), [`EnvelopeRevision`](../api/types/struct.EnvelopeRevision.html).

## Rules and invariants

- Rotation, password change and regeneration require an unlocked session. Rotation and password change also verify the current password against the newest envelope before any write.
- A new Vault Key version is strictly greater than every existing version. Versions are nonzero and unique.
- The dual-key envelope is replaced by the single-key envelope only after the new snapshot is written and old objects are deleted.
- Change records are applied in strict revision order during rotation. A gap stops the rotation with `app.sync.paused`; it never skips a revision.
- Rotation gives up after 8 convergence rounds. The limit is a private constant, not a configuration key.
- The File Key list is copied unchanged into the dual and single envelopes. Rotation never re-encrypts file contents.
- Only one rotation can be open in the vault. `RotationStarted` is rejected while another rotation is open, and `rotation_guard` rejects a pending op started by another device.
- A rotation replaces the recovery set at the end and reports five copies. The set stays unacknowledged until `AcknowledgeRecoveryKeys`.
- Password change never changes the Vault Key, the File Key or the recovery set. Regeneration never changes the envelope or any key.
- Every successful operation leaves the saved key blob matching the newest envelope, so a launch restore and the next commit use the same keys.
- The persisted journal strings are a contract. `rotation_step` recognizes exactly the seven working values; `done` and any unknown value map to step 0. Renaming a state requires updating that function.
- Argon2 parameters for a newly sealed envelope come from `[argon2]` at seal time. Opening uses the parameters recorded in the envelope header.

## Limitations and trade-offs

- The File Key is never rotated in this release. An exposed File Key stays valid for existing and future encrypted files; rotation protects only vault objects.
- Password change re-wraps the same keys. If someone copied an envelope and knows the old password, the new password does not revoke their access. Rotate the Vault Key as well.
- Rotation rewrites the whole snapshot and may apply newer change records several times. Cost grows with vault size and with concurrent write activity.
- Rotation deletes old snapshots, change records and envelopes, but provider trash, versioning or history may keep the bytes. Deleting an object is not a cryptographic erasure of the old Vault Key.
- The new recovery set is uploaded at the end of rotation, and the previous copies are not deleted in that run. The next rotation's `prune_stale_recovery` removes objects outside the stored lookup list; until then, pre-rotation copies can remain on the provider.
- Password-change resume is weaker than rotation resume. It re-runs the flow rather than continuing from a journal state, and it needs a password that opens the newest envelope.
- Rotation resumption depends on exact journal strings. An unknown value is treated as step 0, which cannot continue an already-open rotation.
- The resume and rollback methods are not wired into the desktop UI. A crash is recoverable through the API, but a normal build has no control for it.
- `MAX_ROTATION_CONVERGENCE` is hard-coded. A vault with continuous writes from other devices can hit `app.sync.paused` and need another attempt.

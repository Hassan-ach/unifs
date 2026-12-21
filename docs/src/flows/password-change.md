# Password change

## Trigger

The user unlocks the vault, opens Settings, and enters the current password and the new password.

`ui-nsh` rejects an empty field locally (`crates/ui-nsh/src/components/settings/password.rs`). Otherwise it sends `Command::ChangePassword { current_password, new_password }` over the bus.

The operation re-wraps the existing key lists under the new password. It does not create, remove or re-version a key.

```mermaid
flowchart TD
    A["Settings password form"] --> B{"Field empty?"}
    B -->|"yes"| C["Local rejection"]
    B -->|"no"| D["Command::ChangePassword"]
    D --> E["Re-wrap existing key lists"]
    E --> F["No key created, removed or re-versioned"]
```

## Steps

1. **ui-nsh** — Settings builds the two `SecretString` values and submits `Command::ChangePassword` (`crates/ui-nsh/src/components/settings/password.rs`). The control is disabled while the request runs.

2. **app** — `commands::execute` runs the change in three phases: `vault_flow::change_password_start`, `change_password_publish` and `change_password_finish`, which call `vault_recovery::change_password_start`, `change_password_publish` and `change_password_finish`. The start phase calls `state.session_state()` first, so the vault must be unlocked; otherwise the result is `app.vault.locked`. `load_store` resolves the Master account and its Vault location.

3. **sync → crypto** — `VaultStore::envelopes` lists the `envelope-<revision>` objects, and `sync::select_envelope` chooses the highest revision. Ties go to the earliest provider creation time, then the smallest provider object id. `crypto::open_envelope` opens that object with the current password. An AEAD failure means the password is wrong and returns `app.vault.invalid_password` before any journal row is written.

4. **app → db** — appends a `journal` row with kind `password_change`, state string `started`, and the request id as operation id. The row is pending and carries no lookup ids. The state strings follow `crypto::PasswordChangeJournal`: `started` corresponds to `Started` with the effect `UploadNewEnvelope`, and `new_envelope_uploaded` to `NewEnvelopeUploaded` with `FinishPasswordChange`.

5. **app → crypto** — makes up to three attempts. Each attempt re-lists the envelopes, re-selects the newest, downloads it, opens it with the current password, and calls `seal_envelope(new_password, opened.revision + 1, opened keys, configured Argon2 policy)`. The new object gets a new salt and nonce. The Vault Key and File Key lists are copied unchanged; only the password wrap and the envelope revision change.

6. **sync → provider** — `VaultStore::publish_envelope` uploads `envelope-<rev+1>` and re-lists. If another object is now the highest envelope, it deletes its own upload and returns `app.envelope.conflict`. The loop then retries from the newest envelope. Three losing attempts return `app.envelope.conflict`.

7. **app → db → provider-gdrive** — `change_password_finish` first re-reads the session envelope revision and the highest Vault Key version. If either moved since the start, it deletes the new upload and returns `app.envelope.conflict`. Otherwise it persists `new_envelope_uploaded` and applies `Finish` in memory. Then `delete_envelopes_except(new_revision)` deletes every envelope below the new revision in the Vault location. The new envelope is already the newest at this point.

8. **app → db** — updates `session.envelope_revision`, saves the same key lists through `save_keys`, and writes the envelope revision into `sync_state` through `update_sync_state`. The final journal write is `done`, which marks the row applied.

9. **protocol → ui-nsh** — the terminal event is `RequestEvent::Completed(CommandResult::PasswordChanged { envelope_revision })`. The password section shows the notice `Password changed`; it does not keep the revision.

No key is rotated. The Vault Key version, the key version in new snapshots and change records, the File Keys and the five recovery copies all stay the same. A recovery key still opens the vault because a recovery copy holds the same key lists; a password change does not touch the recovery set. Creation writes the Key Envelope at revision 1, so the first successful change returns `envelope_revision` 2; the test asserts that value.

```mermaid
flowchart TD
    A["change_password_start"] --> B["Require unlocked session; load Master store"]
    B --> C["Select newest envelope; open with current password"]
    C --> D["Journal started"]
    D --> E["Attempt: seal at revision + 1; publish"]
    E --> F{"Another envelope newest?"}
    F -->|"yes"| G["Delete own upload; retry from newest"]
    G --> E
    G -->|"third loss"| K["app.envelope.conflict"]
    F -->|"no"| H["Journal new_envelope_uploaded"]
    H --> I["Delete older envelopes"]
    I --> J["Save keys and sync state; journal done"]
```

## Sequence diagram

This shows the happy path, a wrong current password, a concurrent envelope write, and the manual resume path after a crash.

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

    U->>UI: current, new
    UI->>A: Command::ChangePassword
    A->>G: list and download newest envelope
    A->>C: open_envelope(current)
    alt current password is wrong
        C-->>A: Aead error
        A-->>UI: app.vault.invalid_password
    else password opens the envelope
        A->>D: journal password_change "started"
        loop up to 3 attempts
            A->>C: seal_envelope(new, revision + 1, same keys)
            A->>S: publish_envelope
            alt another envelope is newest
                S-->>A: app.envelope.conflict
            end
        end
        A->>D: journal "new_envelope_uploaded"
        A->>G: delete every other envelope
        A->>D: journal "done"
        A-->>UI: PasswordChanged { envelope_revision }
    end
    alt process died with a pending journal
        UI->>A: UnifsApp::resume_password_change(current, new)
        A->>D: read pending password_change journal
        Note over A: re-runs from the newest envelope with the stored request id
    end
```

## Failure paths

| Failure | Where it stops | Result and durable state | What the user sees |
| --- | --- | --- | --- |
| Vault is locked | `session_state` at the start of `change_password_start` | `app.vault.locked`; nothing written | Error notice: `Unlock the vault to continue.` |
| New password is empty | `require_new_password` before `change_password_start` | `app.vault.password_required`; nothing written | The kind hint with the code |
| Current password is wrong | `open_envelope` before the journal write | `app.vault.invalid_password`; no `password_change` row | Error notice: `A vault was found, but that password is not correct.` |
| Another device replaces the newest envelope | retry loop, or the final generation check in `change_password_finish` | `app.envelope.conflict` after three attempts, or at the finish check when the session revision or key version moved; the new upload is deleted and the old envelope may still exist | Error notice: `Another change conflicted with this action.` |
| A concurrent change makes the newest envelope unreadable with the current password | re-open inside the loop | `app.vault.invalid_password`; the `started` journal row remains pending | The password error. Resume needs the password that opens the newest envelope. |
| Sealing fails, for example because the configured Argon2 policy is outside the configured limits | `seal_envelope` | `crypto.integrity.kdf_bounds`; the journal row is pending at `started` | The catalog message for the crypto code |
| Old-envelope deletion fails | `delete_envelopes_except` | A `provider.*` code; the new envelope is newest, both envelopes may exist, the journal is pending at `new_envelope_uploaded` | The provider message; the new password works |
| Sync-state write or journal finalisation fails | `update_sync_state` or `finish_key_journal` | A `db.*` code, typically `db.storage.failed`; the new envelope and saved keys are already in place | The database message; the new password works |
| Process dies after `started` | Any later phase | A pending `password_change` row; no startup scan resumes it | Nothing automatic; recovery is the manual API call below |

Resume does not replay the persisted journal state. `UnifsApp::resume_password_change` reads the pending row for its request id, then re-reads the newest envelope and runs the same flow again at `revision + 1`. If the crash happened after the new envelope was published, pass the new password, not the old one.

The resume method does not unlock the vault. On the default settings a launch session is restored when the stored key blob and the local projection are available, so the call can proceed. With password-at-every-launch enabled there is no session after a restart and the call returns `app.vault.locked` until the user unlocks first.

After a completed change, the old password stops opening the vault with `app.vault.invalid_password`. The app test `password_change_replaces_the_envelope_wrap_only` pins that result and the new envelope revision. The test `a_failed_password_attempt_leaves_no_pending_journal` pins that a wrong password leaves no journal behind.

```mermaid
flowchart TD
    A["Change failure"] --> B{"Stage"}
    B -->|"locked"| C["app.vault.locked; nothing written"]
    B -->|"wrong current password"| D["app.vault.invalid_password; no journal"]
    B -->|"newest replaced or unreadable"| E["envelope.conflict or invalid_password; started row may remain"]
    B -->|"seal"| F["crypto.integrity.kdf_bounds; journal at started"]
    B -->|"old-envelope delete"| G["provider.*; new envelope newest; new password works"]
    B -->|"sync-state or journal finalise"| H["db.*; new envelope and keys in place"]
    B -->|"process dies"| I["Pending row; no startup resume"]
```

## Links

- Concepts: [Vault Key rotation and password change](../concepts/vault-key-rotation.md), [Key hierarchy](../concepts/key-hierarchy.md), [Operation journals](../concepts/operation-journals.md), [UI and core message bus](../concepts/ui-bus.md), [Error model](../concepts/error-model.md), [Sync protocol](../concepts/sync-protocol.md).
- Crates: [ui-nsh](../crates/ui-nsh.md), [app](../crates/app.md), [crypto](../crates/crypto.md), [sync](../crates/sync.md), [db](../crates/db.md), [protocol](../crates/protocol.md), [provider-gdrive](../crates/provider-gdrive.md).
- Architecture: [Architecture](../architecture.md), [Runtime](../runtime.md), [Data layout](../data-layout.md), [Glossary](../glossary.md).
- Rustdoc: [`Command`](../api/protocol/enum.Command.html), [`CommandResult`](../api/protocol/enum.CommandResult.html), [`PasswordChangeJournal`](../api/crypto/struct.PasswordChangeJournal.html), [`PasswordChangeState`](../api/crypto/enum.PasswordChangeState.html), [`open_envelope`](../api/crypto/fn.open_envelope.html), [`seal_envelope`](../api/crypto/fn.seal_envelope.html), [`select_envelope`](../api/sync/fn.select_envelope.html), [`EnvelopeRevision`](../api/types/struct.EnvelopeRevision.html), [`JournalKind`](../api/db/enum.JournalKind.html), [`UnifsApp`](../api/app/struct.UnifsApp.html).

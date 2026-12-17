# Open questions

Things this book could not confirm from the code. Each entry names the file and line where the question arises. They are questions, not tasks: none of them changes the documented behavior.

```mermaid
flowchart LR
    CODE["Code shows a decision"] --> Q["Question: why this way?"]
    Q --> ANSWER["One or two sentence answer"]
    ANSWER --> PAGE["Linked concept page"]
    Q -.-> C1["Why questions"]
    Q -.-> C2["Inconsistencies"]
    Q -.-> C3["Unconfirmed behavior"]
    Q -.-> C4["Unused or unwired code"]
```

## Why questions

The code shows the decision; it does not show the reason. Answer in one or two sentences and the answer belongs in the linked concept page.

1. Why are there five recovery copies? `crates/crypto/src/journal.rs` fixes `RECOVERY_SET_SIZE = 5` and `crates/app/src/vault_create/` creates five. Is five a product rule or a distribution requirement?
2. Why does one worker thread execute every command? `crates/app/src/dispatch.rs` routes all commands through a single worker. Is serialization required for vault correctness, or is it a simplicity choice?
3. Why these compaction defaults: `max_records = 100`, `max_age = 7 days`, `keep_snapshots = 3`? They are in `crates/support/src/config/fields.rs`; the reason for the values is not recorded.
4. Why is the same 4096-byte cap used for a key blob body and for envelope ciphertext, when the AEAD tag reduces the usable body to 4080 bytes? `crates/crypto/src/keys.rs` and `crates/crypto/src/envelope.rs` disagree by 16 bytes.
5. Why does the dev local provider persist its state to disk? `crates/provider-local/src/persist/mod.rs` writes a state file. Was persistence needed to test restarts, or only to keep objects across launches?
6. Why are there no scheduled integrity checks? A file is verified when it is downloaded, but `crates/app/src/sync_flow.rs` does not scan stored parts.
7. Why are old recovery copies left in provider storage after a Vault Key rotation? `crates/app/src/vault_rotation/rotate.rs` replaces the lookup list but does not delete the old copy objects.

```mermaid
flowchart LR
    W["Why questions"]
    W --> N["Magic numbers<br/>5 recovery copies, compaction defaults,<br/>4096-byte cap"]
    W --> D["Design tradeoff<br/>one worker thread"]
    W --> G["Gaps<br/>no integrity scan,<br/>old recovery copies kept"]
    W --> T["Dev tooling<br/>persisted local provider state"]
```

## Inconsistencies

- `crates/vault/tests/compaction_planning.rs:103` names a test `a_missing_snapshot_triggers_when_records_exist`, but `crates/vault/src/compaction.rs:142` triggers on `snapshots.is_empty() && live_revision.0 > 0`, whether or not records exist.
- `crates/vault/src/compaction.rs:114-131` ignores record names at or below the base snapshot in its gap check, while `:155-161` schedules all of them for deletion. Is such input expected, or a caller error?
- `crates/provider-gdrive/tests/stat_and_delete.rs:174` is named `a_forbidden_delete_is_not_reported_as_missing`, but the assertion at `:192` expects `provider.delete.not_found`.
- `crates/db/src/database/mod.rs:10-11` labels the local flavor `local-2` while `LOCAL_USER_VERSION` equals `SCHEMA_VERSION` (3). Does `local-2` track a separate revision or only a flavor?
- `crates/storage/src/upload/pieces.rs:182` timestamps a rollback with `journal.updated_at` instead of the clock.
- `crates/storage/src/upload/control.rs:13` maps both `ChecksumMismatch` and `MetadataMismatch` to `FlagReason::MetadataMismatch`, while the download path keeps them distinct at `crates/storage/src/download/mod.rs:117-119`.
- `crates/storage/src/placement.rs:325` reports `InsufficientSpace { available: required_total - consumed }`, which is not the accounts' free space as `plan_placement` reports it.
- `crates/protocol/src/error.rs:248` classifies `QueryReplyClosed` as `Transient`; every other "closed" variant is `Bug`.
- `crates/app/src/error.rs:38,138` defines `app.database.unavailable`; `ui-nsh` maps it to an exact sentence. Engine codes still use the kind hint plus the code.
- `accounts.provider_references` is CBOR and validated, but every writer stores an empty map (`crates/app/src/accounts/connect.rs:189,218`, `crates/app/src/vault_rebind/common.rs:30`). Is it reserved for provider folder or file ids?
- `sync_state.remote_revision` and `meta.local_revision` are written separately (`crates/app/src/commit.rs:345`, `crates/db/src/apply/mod.rs:216`) and no code compares them. Should they always be equal?
- Envelope discovery sorts and selects by object-name revision but returns the header revision without comparing the two (`crates/app/src/vault_rebuild.rs:59-66`, `crates/crypto/src/envelope.rs:131-158`). Should a mismatch be rejected?
- Changing `container.segment_size` after files exist can break range reads: downloads use the current setting (`crates/app/src/files/download.rs:76`) while the container header keeps the upload-time size (`crates/crypto/src/container/header.rs:109-110`). No test covers this.
- `StorageConfig::container_segment_size_bytes` is persisted and validated (`crates/types/src/config.rs:14,47-50`), but no app path reads it; upload, download and vault encoding use `AppConfig::container_segment_size`.
- `NodeRecordPatch::encryption_mode` exists and the vault applies it (`crates/types/src/records/node.rs:79`, `crates/vault/src/state/apply.rs:122-123`), but no command sets it after creation. A change without re-upload makes the record disagree with the stored bytes.
- File download derives the per-file key from `NodeRecord::key_version` without checking it against the File Key list (`crates/app/src/files/download.rs:66-71`); vault objects do compare key versions (`crates/vault/src/stored.rs:106-108`).
- An upload whose commit is absent deletes unreferenced parts and marks the journal `RolledBack`, but never deletes the `Pending` node (`crates/app/src/files/upload.rs:257-272`); recovery deletes a `Pending` node only while the journal is still pending (`crates/app/src/recovery/mod.rs:94-101`).
- `FlagReason::ProviderObjectMissing` exists in the protocol, but no storage path produces it (`crates/protocol/src/dto.rs:71-77`); a missing object surfaces as a provider `not_found` error.
- A download flag is published as `GlobalEvent::FileFlagged` but is not visible to `Query::GetFile`: download is classified as non-mutating, so the query-side flag map is not refreshed (`crates/app/src/dispatch.rs:192,223`, `crates/app/src/queries/source.rs:116`).
- An app-hash mismatch is collapsed into `ProviderChecksumMismatch` when it becomes a protocol flag reason (`crates/app/src/progress.rs:95`), losing the distinction between the two hashes.
- Rotation keeps the old recovery copies and only replaces the lookup list (`crates/app/src/vault_rotation/rotate.rs:373-408,463`).
- If the rotation's `started` journal write fails after `RotationStarted` is applied, the vault stays open for rotation with no local journal. `resume_rotation` then returns `app.operation.not_found`, and a fresh attempt is rejected with `vault.replay.rotation_open`; no repair path was found (`crates/app/src/vault_rotation/rotate.rs:149-193`).
- `resume_password_change` ignores the persisted state string, re-runs from the newest envelope and does not unlock (`crates/app/src/builder/app.rs:39-57`); no production caller exists, and startup recovery skips key journals (`crates/app/src/recovery/mod.rs:79-84`).
- Role assignment at creation is index-based: `crates/app/src/vault_create/context.rs` gives `Backup` to the entry at `index == 1`. If the Master is not the first `ordered_pending` entry, no account receives the `Backup` role.
- `UnifsApp::rollback_recovery_replacement` does not inspect the journal state; called after `user_confirmed` it deletes the new copies although the old ones are already gone.
- Recovery-key unlock uploads the new recovery copies before persisting the `recovery_set_replacement` journal (`crates/app/src/vault_recovery/unlock.rs`, then `start_recovery_unlock`). A crash between the two leaves copies with no journal row to roll back.
- `migration::remove_secondary` leaves the copied parts, the journal and its reservations in place when the final `commit_ops` fails, while the stale-projection path rolls them back (`crates/app/src/migration/mod.rs`). Is the asymmetry deliberate?

- Used-recovery-copy deletion depends on the local lookup list: `prepare_recovery_unlock` reads `previous_lookups` from this device's database (`crates/app/src/vault_recovery/unlock.rs`) and confirmation deletes only those names (`crates/app/src/vault_recovery/keys.rs`). On a device that never stored the old list, the used copy stays and the key can still open the vault. Is deletion meant to be device-local, or should confirmation scan the provider?
- After a recovery unlock, the backup pass is only queued: `publish_rebuilt` sets `backup_due` (`crates/app/src/vault_rebuild.rs:278`), the command deletes old envelopes on the Master account (`crates/app/src/vault_flow.rs:241`), and the mirror runs afterwards from `maintenance::run` (`crates/app/src/dispatch.rs:220`). Confirmation of a new recovery set deletes the previous copies only on the Master account (`crates/app/src/vault_recovery/keys.rs:93-96`). Should the unlock delete from Backup directly instead of relying on the later best-effort mirror?

- `crates/db/src/apply/mod.rs:81-85` compares the journaled revision with the `revision` argument but applies the `op` argument without comparing the journaled operation.
- `issues/accepted-by-design.md` has stale configuration references: DESIGN-13 cites `config.toml.example:56-58` (the `[gdrive]` keys are at `:56-57`) and DESIGN-16 cites `crates/protocol/src/dto.rs:115` and `crates/app/src/queries/mod.rs:246` (now `:117` and `:243`).

```mermaid
flowchart LR
    I["Inconsistencies"]
    I --> N["Names vs behaviour<br/>test names, version label"]
    I --> E["Error mapping<br/>flag reasons, error kinds"]
    I --> R["Revision bookkeeping<br/>local vs remote revision,<br/>envelope header vs name"]
    I --> M["Missing cleanup<br/>Pending node, old recovery copies,<br/>rotation journal"]
    I --> S["Schema vs writers<br/>provider_references, encryption_mode,<br/>segment size"]
```

## Unconfirmed behavior

- Is the query context meant to stay stale after a non-mutating command? `crates/app/src/dispatch.rs:192,223` refreshes it only after mutations, while unlock commands are excluded from that class (`crates/app/src/ops.rs:278-287`). `QueryContext::session_state` can therefore still report `Locked` after a successful unlock (`crates/app/src/queries/source.rs:163-165`). The same gap applies to an inline `CancelOperation` and to replayed commands, so a query can briefly miss a flag set by a cancellation.
- Does the desktop host run `recover_interrupted`? `ui-nsh` never calls it, so on a desktop-only host abandoned storage journals and Master-move or recovery rows persist until `unifsd` starts.
- In the locked-repair reconnect path, `crates/app/src/accounts/connect.rs` sets `runtime.record.status = Active` on the existing runtime and then reinserts a `record` whose fields were not updated. Which status is meant to be durable?
- The Master move has no in-process resume; startup recovery abandons a pending move and marks its journal failed (`crates/app/src/master_move.rs`, `crates/app/src/recovery/mod.rs`). Is abandoning after the role swap always safe?
- Are overlapping sync polls intended? `crates/app/src/sync_task.rs:39-46` spawns a poll on every tick without waiting for the previous one.
- Why does `sync_task` sleep with `tokio::time::sleep` instead of the injected `Clock` and the exported `sleep_ms` (`crates/app/src/sync_task.rs:31`)? The project rule says time enters through ports.

- Does a canceled Google Drive authorization leave a live grant? `crates/provider-gdrive/src/factory.rs:210` checks cancellation after the code exchange but does not revoke it.
- Can an OS keyring accept a 4096-byte secret? `crates/credstore/src/keyring_store.rs:47` enforces the bound before the backend, and no test exercises a real keyring.
- Is `MESSAGE_CATALOG` meant to feed later UI text? `crates/protocol/src/catalog.rs:1` has no consumer outside its own test.
- Is the provider contract suite meant to cover the dev factory? `crates/testkit/src/contract/identity.rs:11` requires `ProviderId::Gdrive`, while the dev factory returns `ProviderId::Local` (`crates/provider-local/src/factory/mod.rs:155`).
- Are the OAuth response pages in the right place? `crates/oauth-kit/src/pages.rs:3` embeds fixtures from `tests/fixtures`.
- Are `GDriveConfig::consent_timeout_ms` and `cancel_poll_interval_ms` user-configurable? `crates/provider-gdrive/src/config.rs:43-45` defines them, but `config.toml.example` has no keys for them.
- Does `cargo nextest run -p testkit` build targets with `required-features = ["test-util"]`? `crates/testkit/Cargo.toml:29-36` marks them, but the behavior is Cargo's, not the repository's.

- `update_sync_state` stores the applied record's `created_at` in `sync_state.last_poll` (`crates/app/src/commit.rs:339-349`, called at `crates/app/src/sync_flow.rs:198`). The field name reads like the time of the poll; is the record time intended?
- Commit verification is driven by the newest snapshot's key version (`crates/app/src/commit.rs:241-258`); with no snapshot the observed head equals the published head, so the check always passes (`crates/sync/src/envelope.rs:87-94`). A rotation that published an envelope but no snapshot is not caught there.
- After a provider delete failure the files stay `Deleting` and the listing hides them (`crates/app/src/queries/mod.rs:108-116`), while the window shows only a banner and has no recovery entry point (`crates/app/src/builder/app.rs:29-37`); the daemon does run `recover_interrupted` at startup (`crates/daemon/src/main.rs:37-68`). A reload makes such a file unreachable from the UI until recovery runs outside the window.

- `AccountRecord::display_identifier` is limited to 320 bytes (`crates/types/src/records/account.rs:73-78`), while the SQLite schema checks 1–320 characters (`crates/db/src/schema.rs:12`) and `provider-api::DisplayIdentifier` counts characters (`crates/provider-api/src/validate.rs:68-73`). A non-ASCII label can pass one layer and fail another.

```mermaid
flowchart LR
    U["Unconfirmed behavior"]
    U --> Q["Query snapshot staleness"]
    U --> P["Polling and clock<br/>overlapping polls, tokio sleep"]
    U --> A["OAuth, keyring and catalog"]
    U --> T["Test coverage and features<br/>contract suite, nextest"]
    U --> F["Field semantics<br/>last_poll, display_identifier"]
```

## Unused or unwired code

- `crates/storage/src/journal/mod.rs:66` and the recovery helpers `reconcile_reservations`, `stale_reservations`, `remaining_upload_parts`, `flag_reason_for_error` and `plan_consolidation` have no caller in `crates/app/src`. Is app recovery meant to consume them?
- `crates/sync/src/envelope.rs` exports `resolve_envelope_race`, but `crates/app/src/commit.rs:241,260` uses `select_envelope` and `verify_commit` instead.
- `crates/sync/src/projection.rs:5` defines `ProjectionPort`, which has no implementation outside tests.
- `crates/app/src/sync_flow.rs:120` matches `PollAction::ResumeAfterRotation { .. }`, so its `request_password` flag has no effect.
- `crates/crypto/src/journal.rs:106` exports `RotationJournal`, but `crates/app/src/vault_rotation/rotate.rs` persists its own step strings.


- `crates/media/src/policy.rs:7` exports `MIN_THUMBNAIL_EDGE`, which is never used; the lower bound comes from `NonZeroU32`.
- `crates/types/src/error.rs:30` declares `ErrorDetail::InternalEncoder`, which is never constructed.
- `crates/support` derives `Serialize` for `AppConfig` while its `Deserialize` expects the nested `AppConfigWire` shape (`crates/support/src/config/mod.rs:44-46` and `crates/support/src/config/wire.rs:1-40`). No code serializes it, and a round trip yields defaults.
- `crates/protocol/src/progress.rs:50` exposes `ProgressCoalescer::reset`, which has no production caller.
- `crates/app/src/error.rs:33,57,67` declares `MissingProvider`, `VaultCreateFailed` and `RecoverySetIncomplete`, and no code in `src/` constructs them.
- `crates/vfs/src/query.rs:10,30` implements `Tree::search` and `Tree::list_children`, which only tests call; production listing and search go through SQLite (`crates/app/src/queries/mod.rs:185`).

```mermaid
flowchart LR
    X["Unused or unwired code"]
    X --> A["app<br/>sync_flow flag, error variants"]
    X --> S["storage and sync<br/>recovery helpers, envelope race,<br/>ProjectionPort"]
    X --> C["crypto, media, types<br/>RotationJournal, thumbnail edge,<br/>InternalEncoder"]
    X --> P["protocol and support<br/>ProgressCoalescer::reset,<br/>AppConfig Serialize"]
    X --> V["vfs<br/>Tree::search, list_children"]
```

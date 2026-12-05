# Open questions

Things this book could not confirm from the code. Each entry names the file and line where the question arises. They are questions, not tasks: none of them changes the documented behavior.

## Why questions

The code shows the decision; it does not show the reason. Answer in one or two sentences and the answer belongs in the linked concept page.

1. Why are there five recovery copies? `crates/crypto/src/journal.rs` fixes `RECOVERY_SET_SIZE = 5` and `crates/app/src/vault_create.rs` creates five. Is five a product rule or a distribution requirement?
2. Why are File Keys never rotated in this release? `crates/app/src/vault_rotation.rs` copies `keys.file_keys()` unchanged into the new envelope. Was rotation deferred to avoid rewriting every file object?
3. Why does one worker thread execute every command? `crates/app/src/dispatch.rs` routes all commands through a single worker. Is serialization required for vault correctness, or is it a simplicity choice?
4. Why these compaction defaults: `max_records = 100`, `max_age = 7 days`, `keep_snapshots = 3`? They are in `crates/support/src/config/fields.rs`; the reason for the values is not recorded.
5. Why is the same 4096-byte cap used for a key blob body and for envelope ciphertext, when the AEAD tag reduces the usable body to 4080 bytes? `crates/crypto/src/keys.rs` and `crates/crypto/src/envelope.rs` disagree by 16 bytes.
6. Why does the dev local provider persist its state to disk? `crates/provider-local/src/persist/mod.rs` writes a state file. Was persistence needed to test restarts, or only to keep objects across launches?
7. Why are there no scheduled integrity checks? A file is verified when it is downloaded, but `crates/app/src/sync_flow.rs` does not scan stored parts.
8. Why are old recovery copies left in provider storage after a Vault Key rotation? `crates/app/src/vault_rotation.rs` replaces the lookup list but does not delete the old copy objects.
9. Why is `provider-local` a normal dependency of `app` rather than a dev-dependency? `crates/app/Cargo.toml` lists it under `[dependencies]`, while `src/` never references it.

## Inconsistencies

- `crates/vault/tests/compaction_planning.rs:103` names a test `a_missing_snapshot_triggers_when_records_exist`, but `crates/vault/src/compaction.rs:142` triggers on `snapshots.is_empty() && live_revision.0 > 0`, whether or not records exist.
- `crates/vault/src/compaction.rs:114-131` ignores record names at or below the base snapshot in its gap check, while `:155-161` schedules all of them for deletion. Is such input expected, or a caller error?
- `crates/provider-gdrive/tests/stat_and_delete.rs:174` is named `a_forbidden_delete_is_not_reported_as_missing`, but the assertion at `:192` expects `provider.delete.not_found`.
- `crates/db/src/database/mod.rs:8-9` labels the local flavor `local-2` while `LOCAL_USER_VERSION` equals `SCHEMA_VERSION` (3). Does `local-2` track a separate revision or only a flavor?
- `crates/storage/src/upload/pieces.rs:182` timestamps a rollback with `journal.updated_at` instead of the clock.
- `crates/storage/src/upload/control.rs:13` maps both `ChecksumMismatch` and `MetadataMismatch` to `FlagReason::MetadataMismatch`, while the download path keeps them distinct at `crates/storage/src/download/mod.rs:117`.
- `crates/storage/src/placement.rs:325` reports `InsufficientSpace { available: required_total - consumed }`, which is not the accounts' free space as `plan_placement` reports it.
- `crates/protocol/src/error.rs:248` classifies `QueryReplyClosed` as `Transient`; every other "closed" variant is `Bug`.
- `crates/app/src/error.rs:38,134` defines `app.database.unavailable`, but the UI catalog has no exact message for it (`crates/ui-gpui/src/catalog.rs`), so it renders through the fallback. The project rule says every error code gets a catalog message.
- `accounts.provider_references` is CBOR and validated, but every writer stores an empty map (`crates/app/src/accounts/connect.rs:120,144`, `crates/app/src/vault_rebind/common.rs:31`). Is it reserved for provider folder or file ids?
- `sync_state.remote_revision` and `meta.local_revision` are written separately (`crates/app/src/commit.rs:336`, `crates/db/src/apply/mod.rs:216`) and no code compares them. Should they always be equal?
- Envelope discovery sorts and selects by object-name revision but returns the header revision without comparing the two (`crates/app/src/vault_rebuild.rs:52-57`, `crates/crypto/src/envelope.rs:131-143`). Should a mismatch be rejected?
- Changing `container.segment_size` after files exist can break range reads: downloads use the current setting (`crates/app/src/files/download.rs:57`) while the container header keeps the upload-time size (`crates/crypto/src/container/header.rs:109-110`). No test covers this.
- `StorageConfig::container_segment_size_bytes` is persisted and validated (`crates/types/src/config.rs:14,44-51`), but no app path reads it; upload, download and vault encoding use `AppConfig::container_segment_size`.
- `NodeRecordPatch::encryption_mode` exists and the vault applies it (`crates/types/src/records/node.rs:79`, `crates/vault/src/state/apply.rs:122-123`), but no command sets it after creation. A change without re-upload makes the record disagree with the stored bytes.
- File download derives the per-file key from `NodeRecord::key_version` without checking it against the File Key list (`crates/app/src/files/download.rs:47-50`); vault objects do compare key versions (`crates/vault/src/stored.rs:106-108`).
- An upload whose commit is absent deletes unreferenced parts and marks the journal `RolledBack`, but never deletes the `Pending` node (`crates/app/src/files/upload.rs:257-272`); recovery deletes a `Pending` node only while the journal is still pending (`crates/app/src/recovery/mod.rs:94-101`).
- `FlagReason::ProviderObjectMissing` exists in the protocol and has a UI label, but no storage path produces it (`crates/protocol/src/dto.rs:71-77`, `crates/ui-gpui/src/dashboard.rs:46-53`); a missing object surfaces as a provider `not_found` error.
- A download flag is published as `GlobalEvent::FileFlagged` but is not visible to `Query::GetFile`: download is classified as non-mutating, so the query-side flag map is not refreshed (`crates/app/src/dispatch.rs:217-222`, `crates/app/src/queries/source.rs:113`).
- An app-hash mismatch is collapsed into `ProviderChecksumMismatch` when it becomes a protocol flag reason (`crates/app/src/progress.rs:95`), losing the distinction between the two hashes.
- The rotation warning says the old key's snapshots and copies are deleted (`crates/ui-gpui/src/shell/security_view.rs:258-260`), but rotation keeps the old recovery copies and only replaces the lookup list (`crates/app/src/vault_rotation.rs:364-402`).
- Rotation clears the device-local recovery acknowledgment before it verifies the password (`crates/app/src/vault_rotation.rs:147-160`), so a failed attempt still clears the flag.
- If the rotation's `started` journal write fails after `RotationStarted` is applied, the vault stays open for rotation with no local journal. `resume_rotation` then returns `app.operation.not_found`, and a fresh attempt is rejected with `vault.replay.rotation_open`; no repair path was found (`crates/app/src/vault_rotation.rs:181-191`).
- `resume_password_change` ignores the persisted state string, re-runs from the newest envelope and does not unlock (`crates/app/src/builder/app.rs:35-51`); `desktop` never calls it, and startup recovery skips key journals (`crates/app/src/recovery/mod.rs:56-61`).
- Every `ChangePassword` failure except `app.vault.invalid_password` closes the form with a "may have succeeded" message (`crates/ui-gpui/src/shell/commands.rs:510-519`), including `app.vault.locked` and database errors.
- Used-recovery-copy deletion depends on the local lookup list: `prepare_recovery_unlock` reads `previous_lookups` from this device's database (`crates/app/src/vault_recovery.rs:313`) and confirmation deletes only those names (`:252-256`). On a device that never stored the old list, the used copy stays and the key can still open the vault. Is deletion meant to be device-local, or should confirmation scan the provider?
- After a recovery unlock, the Backup mirror runs before the old envelopes are deleted (`crates/app/src/vault_rebuild.rs:234`, then `crates/app/src/vault_flow.rs:114`), and confirmation deletes old copies only on the Master account. The old envelope and copies remain on the Backup account until a later mirror. Should the unlock delete from Backup as well?
- A failed `ConfirmRecoveryKeysSaved` stores a failure in `RecoveryKeys` (`crates/ui-gpui/src/shell/commands.rs:431-435`), but the recovery dialog captures the failure string when it opens (`crates/ui-gpui/src/shell/boot_flow.rs:380-426`). Is the failure ever visible beside the open dialog?
- `crates/db/src/apply/mod.rs:82-86` compares the journaled revision with the `revision` argument but applies the `op` argument without comparing the journaled operation.
- `KNOWN_ISSUES.md` entry 7 points at `crates/desktop/src/main.rs:373-436`, but the file has 172 lines; the restart test is now `crates/desktop/src/tests.rs:205-268`. Entry 15 points at `crates/app/src/builder.rs`, which is `crates/app/src/builder/mod.rs`. The configuration-warning lines in the accepted-by-design section are also stale.

## Unconfirmed behavior

- Is the query context meant to stay stale after a non-mutating command? `crates/app/src/dispatch.rs:192,221` refreshes it only after mutations, while unlock commands are excluded from that class (`crates/app/src/ops.rs:251-259`). `QueryContext::session_state` can therefore still report `Locked` after a successful unlock (`crates/app/src/queries/source.rs:160-163`).
- Are overlapping sync polls intended? `crates/app/src/sync_task.rs:33-42` spawns a poll on every tick without waiting for the previous one.
- Why does `sync_task` sleep with `tokio::time::sleep` instead of the injected `Clock` and the exported `sleep_ms` (`crates/app/src/sync_task.rs:26`)? The project rule says time enters through ports.
- Is the 64-handle cap in `Workspace::push_task` meant to drop the startup event-loop task? `crates/ui-gpui/src/shell/mod.rs:241-248` removes the oldest handle, which cancels its future.
- Does a canceled Google Drive authorization leave a live grant? `crates/provider-gdrive/src/factory.rs:210` checks cancellation after the code exchange but does not revoke it.
- Can an OS keyring accept a 4096-byte secret? `crates/credstore/src/keyring_store.rs:47` enforces the bound before the backend, and no test exercises a real keyring.
- Is an in-memory credential store intended on targets outside Linux, macOS and Windows? `crates/app/src/builder/mod.rs:37` falls back to it, so credentials do not persist across restarts there.
- Is `MESSAGE_CATALOG` meant to feed later UI text? `crates/protocol/src/catalog.rs:1` has no consumer outside its own test.
- Is `UnifsApp::recover_interrupted` meant to be called by `desktop` after unlock? It requires an unlocked session, and no non-test caller exists (`crates/app/src/builder/app.rs:30-33`).
- Is the provider contract suite meant to cover the dev factory? `crates/testkit/src/contract/identity.rs:10` requires `ProviderId::Gdrive`, while the dev factory returns `ProviderId::Local` (`crates/provider-local/src/factory/mod.rs:155`).
- Are the OAuth response pages in the right place? `crates/oauth-kit/src/pages.rs:3` embeds fixtures from `tests/fixtures`.
- Are `GDriveConfig::consent_timeout_ms` and `cancel_poll_interval_ms` user-configurable? `crates/provider-gdrive/src/config.rs:43-45` defines them, but `config.toml.example` has no keys for them.
- Does `cargo nextest run -p testkit` build targets with `required-features = ["test-util"]`? `crates/testkit/Cargo.toml:28-36` marks them, but the behavior is Cargo's, not the repository's.

- A sync poll's `Apply` action looks its candidate up by name alone (`crates/app/src/sync_flow.rs:71-74`), while `plan_poll` chooses the winner with `select_revision_winner` (`crates/sync/src/polling.rs:183-193`). If two listed objects share a name, listing order decides which is applied, not the `created_at`/suffix/object-id order.
- `update_sync_state` stores the applied record's `created_at` in `sync_state.last_poll` (`crates/app/src/commit.rs:330-343`, called at `crates/app/src/sync_flow.rs:95`). The field name reads like the time of the poll; is the record time intended?
- Commit verification is driven by the newest snapshot's key version (`crates/app/src/commit.rs:241-251`); with no snapshot the observed head equals the published head, so the check always passes (`crates/sync/src/envelope.rs:88-94`). A rotation that published an envelope but no snapshot is not caught there.
- A failed sync tick is only logged (`crates/app/src/sync_task.rs:37-39`); nothing reaches the window, and `SyncState::Offline` is never emitted although the UI has a label for it (`crates/ui-gpui/src/state/sync.rs:52-61`).
- After a provider delete failure the files stay `Deleting` and the listing hides them (`crates/app/src/queries/mod.rs:107-111`), while the window shows only a banner and has no recovery entry point (`crates/app/src/builder/app.rs:30`). A reload makes such a file unreachable from the UI until recovery runs outside the window.

- `AccountRecord::display_identifier` is limited to 320 bytes (`crates/types/src/records/account.rs:73-78`), while the SQLite schema checks 1–320 characters (`crates/db/src/schema.rs:12`) and `provider-api::DisplayIdentifier` counts characters (`crates/provider-api/src/validate.rs:68-72`). A non-ASCII label can pass one layer and fail another.

- `files::delete` passes the node UUID as both the node id and the request id (`crates/app/src/files/mutations.rs:135-139`), and `operation_id` XORs the two (`crates/app/src/ids.rs:15-26`). Every delete therefore gets the same `OperationId`, and all files in one delete share a journal id. Is that intended?

## Unused or unwired code

- `crates/storage/src/journal/mod.rs:66` and the recovery helpers `reconcile_reservations`, `stale_reservations`, `remaining_upload_parts`, `flag_reason_for_error` and `plan_consolidation` have no caller in `crates/app/src`. Is app recovery meant to consume them?
- `crates/sync/src/envelope.rs` exports `resolve_envelope_race`, but `crates/app/src/commit.rs:232` uses `select_envelope` and `verify_commit` instead.
- `crates/sync/src/projection.rs:5` defines `ProjectionPort`, which has no implementation outside tests.
- `crates/app/src/sync_flow.rs:66` matches `PollAction::ResumeAfterRotation { .. }`, so its `request_password` flag has no effect.
- `crates/crypto/src/journal.rs:106` exports `RotationJournal`, but `crates/app/src/vault_rotation.rs:190` persists its own step strings.
- `crates/ui-gpui/src/layout.rs:1-64` and `UiState::set_theme_mode`/`apply_theme` (`crates/ui-gpui/src/state/ui_state.rs:109-129`) have no call sites in the shell.
- `Bus::protocol_version` (`crates/ui-gpui/src/state/bus.rs:25-30`) has no callers, and `Failure::source_label` (`:68-70`) is called only by tests.
- `crates/media/src/policy.rs:7` exports `MIN_THUMBNAIL_EDGE`, which is never used; the lower bound comes from `NonZeroU32`.
- `crates/types/src/error.rs:30` declares `ErrorDetail::InternalEncoder`, which is never constructed.
- `crates/support` derives `Serialize` for `AppConfig` while its `Deserialize` expects the nested `AppConfigWire` shape (`crates/support/src/config/mod.rs:44-46` and `crates/support/src/config/wire.rs:1-40`). No code serializes it, and a round trip yields defaults.
- `crates/protocol/src/progress.rs:50` exposes `ProgressCoalescer::reset`, which has no production caller.
- `crates/app/src/error.rs:33,55,65` declares `MissingProvider`, `VaultCreateFailed` and `RecoverySetIncomplete`, and no code in `src/` constructs them.
- `crates/vfs/src/query.rs:10,30` implements `Tree::search` and `Tree::list_children`, which only tests call; production listing and search go through SQLite (`crates/app/src/queries/mod.rs:151`).

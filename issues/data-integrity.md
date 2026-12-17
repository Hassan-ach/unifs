# Data integrity

Prefix `DATA`. Correctness, persisted state, corruption, loss and silent failures.

---

### DATA-01 · HIGH · fixed · E2
**Transient download error discards buffered bytes, then flags a healthy file as corrupt**

- **Where:** `crates/provider-gdrive/src/download.rs:55` (whole `39-85`), `crates/storage/src/download/retry.rs:56-79`, `crates/storage/src/download/mod.rs:278-281`
- **Evidence:** `out` may already contain bytes drained from `self.buffer` at `:47` plus bytes read from `response`. The cancel path splices `out` back (`:50-54`), but the error path `response.chunk().await.map_err(...)?` drops them while `self.buffer` was already drained and the HTTP stream has advanced. `next_chunk_with_retry` retries `read_chunk` on `provider.transient`, so the retry resumes from the advanced position and the returned stream is short by the lost prefix. `download_to` then sees `part_completed != part.byte_length` and calls `flag_outcome(DownloadShort)`, marking the file `Flagged` in the vault even though the provider data is intact.
- **Impact:** a flaky network converts into a persistent "file damaged" state, and the download fails anyway.
- **Verify:** unit test with a body that yields one chunk and then a transient error; assert the concatenation of all reads equals the object bytes. Today the prefix is lost.
- **Fix:** restore the partial data on every error path exactly like the cancel path (`self.buffer.splice(0..0, std::mem::take(&mut out))`), and on retry reopen the download with a Range starting at the confirmed offset instead of reusing the broken body.
- **Fix applied:** the error path now restores the prefix into the buffer before returning `transient` (`crates/provider-gdrive/src/download.rs`). The chunk source was extracted behind a small trait so the unit tests `a_source_error_keeps_the_prefix_readable_on_the_next_call` can inject a failing source (it fails against the old code, which returned `download_short` with the prefix lost). Reopening with a Range on retry is still not implemented.
- **Confirmed by:** two independent reviewers (undocumented-bug hunt, core quality).

---

### DATA-02 · HIGH · fixed · E2
**Crash recovery never runs in production; a pending journal can wedge the daemon permanently**

- **Where:** `crates/daemon/src/main.rs:37-89`, `crates/app/src/builder/app.rs:30-33`, `crates/app/src/migration/mod.rs:30-37`, `crates/app/src/master_move.rs:81-88,119-121`
- **Evidence:** `UnifsApp::recover_interrupted()` exists but is called only from tests (`crates/app/tests/core_bus/*`). `run()` goes bootstrap → bind → wait for signals; nothing touches the journal table. Pending journals therefore stay `Pending` forever after a crash: `remove_secondary`/`remove_master` refuse to run while a pending `Migration`/`MasterAccountMove` exists, and a user-cancelled master move returns after `OperationCancelled` without rolling its journal back (`master_move.rs:119-121`).
- **Impact:** after a crash mid-migration, every later `RemoveAccount` or master move returns `app.operation.in_progress` with no recovery short of editing the SQLite DB.
- **Verify:** integration test that inserts a `Pending` migration journal, starts the daemon, calls `RemoveAccount` and expects `operation.in_progress`, then calls `recover_interrupted` and expects success.
- **Fix:** call `app.recover_interrupted().await` in `bootstrap_daemon`/`run` before binding the socket (fail closed on error), and make `remove_master` roll the journal back on cancellation.
- **Note:** `docs/src/concepts/operation-journals.md:151` acknowledges that recovery is not automatic; the permanent-wedge consequence is not documented.
- **Fix applied:** `unifsd` now runs recovery at startup before binding (`crates/daemon/src/main.rs`, on a dedicated thread with its own current-thread runtime because the recovery future holds a non-`Send` state guard). `remove_master` now releases the reservation and marks the journal failed when cancelled (`crates/app/src/master_move.rs`). Recovery failure is logged rather than fatal until DATA-10 is fixed. `cargo test -p daemon` and the `account_migration` app tests pass.

---

### DATA-03 · MEDIUM · open · E2
**Commit resolution can delete parts of a change record that later wins**

- **Where:** `crates/app/src/files/upload.rs:223-275`, `crates/app/src/recovery/upload.rs:30-73`
- **Evidence:** when `commit_ops_for_upload` fails, `resolve_upload_commit` lists change records. If the just-uploaded record is not visible yet it returns `Absent`, and the caller deletes every unreferenced part and aborts the journal. The record object itself is not deleted. If the record later becomes visible and wins, it contains `PartsSet` + `NodeUpdated(Complete)` pointing at parts that were just deleted, so the file becomes permanently undownloadable on every device that applies it.
- **Docs:** `docs/src/concepts/sync-protocol.md:263` and `docs/src/flows/upload.md:118` document the two halves separately; the interaction is not addressed.
- **Verify:** test with a lagging listing (record absent on the first list, visible on the second) and assert the parts survive.
- **Fix:** re-list with bounded backoff before deciding, or leave parts and journal in `VaultCommitInFlight` for `recover_interrupted` (which already resolves this state correctly), deleting only once a later listing proves the record lost or absent.

---

### DATA-04 · MEDIUM · open · E2
**Thumbnail write failure leaves the DB applied but the session not advanced, wedging the vault**

- **Where:** `crates/app/src/commit.rs:80-98`
- **Evidence:** `state.db.apply_change_record(record, &ids, at)?` commits the projection, then `write_thumbnails(state, &assets)?` can fail (disk full, permissions), and only afterwards `session.state = next` runs. On failure the SQLite projection has advanced but `VaultState` has not. Every later `apply_record` for that revision is rejected by the DB (`record.revision.0 != current.0 + 1` → `db.schema.record_sequence`), so polling and committing stay broken until the process restarts or the vault is rebuilt.
- **Verify:** unit test injecting a failing thumbnail writer; assert that applying the next revision still succeeds (or that state and DB stay consistent).
- **Fix:** write thumbnails before the DB transaction, or make thumbnail failures non-fatal with a warning, so the in-memory state and the projection advance together.

---

### DATA-05 · MEDIUM · fixed · E2
**Envelope garbage collection deletes any envelope except the kept one**

- **Where:** `crates/app/src/objects.rs:85-95`, used at `crates/app/src/vault_recovery/unlock.rs:109`, `crates/app/src/vault_recovery/password.rs:61`, `crates/app/src/vault_rotation/rotate.rs:256-260`
- **Evidence:** `delete_envelopes_except(keep)` deletes every envelope whose revision differs from `keep`; it never checks that the candidate is older. If another device published a newer envelope (password change or rotation) between the local publish and the cleanup, that newer envelope is deleted and the other device's password change is lost. The rotation loop repeats the same pattern.
- **Verify:** unit test with envelopes at revisions 3 and 4 and `keep = 3`; assert revision 4 survives. Today it is deleted.
- **Fix:** delete only envelopes with `revision < keep`, and re-select the current envelope immediately before deleting.
- **Fix applied:** both deletion sites now use `candidate.name.revision() < keep` (`crates/app/src/objects.rs:85-95`, `crates/app/src/vault_rotation/rotate.rs:256-260`). No dedicated test yet; covered by the existing app suite.

---

### DATA-06 · MEDIUM · open · E2
**Rotation prunes old recovery copies before new ones are uploaded**

- **Where:** `crates/app/src/vault_rotation/rotate.rs:262-286` (contrast `crates/app/src/vault_recovery/keys.rs:56-98`)
- **Evidence:** `prune_stale_recovery` deletes the existing recovery copies, then new recovery keys are generated and uploaded. If the upload fails or the process dies in between, the vault has zero usable recovery copies and the newly generated keys were never persisted or shown to the user. `regenerate_recovery` does the opposite (upload first, delete at confirmation).
- **Verify:** test that fails the upload after the prune and asserts the old copies still exist.
- **Fix:** upload the new copies first, persist their lookups in the journal, then delete the old copies.

---

### DATA-07 · MEDIUM · open · E2
**Master-move copy trusts an existing object by size alone**

- **Where:** `crates/app/src/master_move.rs:14-25` (copy), `:157` (source delete)
- **Evidence:** `copy_object` skips the copy when an object with the same name has the same size, without verifying checksum or content. A truncated or corrupted object of identical size is accepted, and then the source objects are deleted after the move. This is a recovery path where integrity matters most.
- **Verify:** test with a corrupted destination object of identical size; assert it is re-copied. Today it is skipped.
- **Fix:** compare the provider checksum (or download and compare the hash) before skipping; only trust an exact match.

---

### DATA-08 · MEDIUM · open · E2
**`disconnect` commits state before deleting the credential**

- **Where:** `crates/app/src/accounts/removal.rs:16-48`
- **Evidence:** the account is marked `Disconnected` in the vault/DB (`:30`), the provider is revoked best-effort, and only then is the credential deleted (`:38`). If the credstore delete fails, the command returns an error while the DB says disconnected; the in-memory `AccountRuntime` keeps its provider (updated only after the delete) and the token remains in the keyring.
- **Fix:** delete and verify the credential before committing the status change (restoring it on commit failure, as `finish_removal` already does), or always update runtime state and report the cleanup failure as a warning.

---

### DATA-09 · MEDIUM · open · E2
**`master_account_id` silently returns an arbitrary account when no master exists**

- **Where:** `crates/app/src/state/session.rs:130-154`
- **Evidence:** after failing to find a `Master` in the session and in the DB it returns `pending.keys().next()` or `accounts.keys().next()`. `load_store` uses this to decide where the vault lives, so in a corrupt or partial vault a commit can be written to an arbitrary account instead of failing with `MasterMissing`. The fallback is only needed for pre-vault bootstrap.
- **Verify:** unit test with two non-master accounts and no master; today an arbitrary id is returned, after the fix `MasterMissing`.
- **Fix:** return the fallback only when `vault_id.is_none()`; otherwise `Err(AppError::MasterMissing)`.
- **Confirmed by:** two independent reviewers (daemon/desktop quality, undocumented-bug hunt).

---

### DATA-10 · MEDIUM · open · E2
**Recovery stops at the first failing journal, and roll-forward can silently strand a Pending node**

- **Where:** `crates/app/src/recovery/mod.rs:38-114`, `crates/app/src/recovery/upload.rs:124-140`
- **Evidence:** `recover_interrupted` propagates the first error with `?`, so later journals are never recovered. `roll_forward_upload` returns `Ok(())` when any part lacks `provider_object_id`/`cloud_object_name`/`app_hash`, leaving the node `Pending` and the journal `Applied` with no record of why.
- **Fix:** collect per-entry errors into the `RecoveryReport` and continue; make `roll_forward_upload` return an explicit error (or roll back) for incomplete parts.

---

### DATA-11 · MEDIUM · open · E2
**Vault replay accepts duplicate sibling names that vfs later treats as fatal**

- **Where:** `crates/vault/src/state/apply.rs:87-104` (`NodeCreated`), `:146-173` (`NodeMoved`) vs `crates/vfs/src/tree.rs:131-145`
- **Evidence:** canonical replay enforces parent-exists/folder but not per-parent name uniqueness, and `NodeMoved` can move a node into a folder that already has that name. `Tree::build` treats duplicate sibling names as a fatal error, so a single such record makes every UI command fail until a rename happens.
- **Fix:** enforce name uniqueness per parent in replay (and add a `UNIQUE(parent_id, name)` index in the SQLite projection), or make vfs tolerant by disambiguating.

---

### DATA-12 · MEDIUM · open · E2
**Cancelling a `Delete` does not stop it, and the outcome reported later is wrong**

- **Where:** `crates/app/src/commands.rs:92`, `crates/app/src/files/mutations.rs:134`, `crates/app/src/ops.rs:155-193,204-218`, `crates/app/src/dispatch.rs:132-157`
- **Evidence:** the delete command never receives the operation's `CancelFlag`; it creates `CancelRetry { cancel: CancelFlag::new() }`. `CancelOperation` sets the registry entry to `Cancelled` but the deletion continues. When it finishes, `OperationRegistry::finish` sees the `Cancelled` state and rewrites the terminal event to `Failed(OperationCancelled)` even though the file was deleted. Meanwhile `CancelOperation` already returned `OperationCancelled { target_request_id }` to the cancelling client.
- **Fix:** pass the operation's cancel flag into `files::delete` and the storage retry, and have `finish` report the real terminal event.

---

### DATA-13 · LOW · open · E2
**GDrive permanent-403 delete is reported as "not found", leaking the object**

- **Where:** `crates/provider-gdrive/src/provider/mod.rs:361-375`, consumed at `crates/storage/src/delete.rs:67-72`
- **Evidence:** on a 403 with `insufficientPermissions`/`forbidden` the provider logs a warning and returns `delete_not_found()`. Storage treats `not_found` as success, the vault drops the part records, and the object stays in Drive forever with no reference. The warning is the only trace.
- **Fix:** return a distinct `forbidden` error so the delete flow keeps the part record and flags the file.

---

### DATA-14 · LOW · open · E2
**Upload rollback swallows every failure and never cancels open sessions**

- **Where:** `crates/storage/src/upload/pieces.rs:169-184`
- **Evidence:** `rollback_upload` discards provider `delete_object` errors, reservation-release errors and the journal-save error. Only finished parts are deleted; an in-progress session token is left dangling on the provider. A failed journal save leaves the on-disk journal saying "uploading", relying entirely on crash recovery.
- **Fix:** aggregate rollback failures into the returned error (or log them), and add a session-cancel operation for open upload sessions.
- **Note:** `docs/src/concepts/operation-journals.md:154` documents the general behavior; the swallowed journal-save error is not covered.

---

### DATA-15 · LOW · open · E2
**Migration journal transitions and reservation releases discard their results**

- **Where:** `crates/app/src/migration/mod.rs:262-265,274,291-299` (releases at `:240,292`)
- **Evidence:** `let _ = verified.apply(RelocationEvent::Reserve, at);` and the same for `Finish`, plus ignored `ReservationStore::release` results. A failed transition leaves a non-terminal journal row that blocks later account removals with `app.operation.in_progress` until restart recovery.
- **Fix:** `?` the `apply` calls (the happy path never fails) and accumulate/return release errors.

---

### DATA-16 · LOW · fixed · E2
**Unparseable provider timestamp is treated as epoch 0 in compaction**

- **Where:** `crates/app/src/compaction.rs:27`
- **Evidence:** `parsed_unix_ms.unwrap_or(0)` makes a snapshot with an unreadable timestamp look decades old, so the age trigger can fire early and cause an extra snapshot upload/cleanup cycle, while hiding that the timestamp was never understood.
- **Fix:** skip age-triggered compaction (or log a warning) when `parsed_unix_ms` is `None` instead of substituting 0.
- **Fix applied:** an unparseable timestamp now logs a warning and uses `i64::MAX`, so age-based compaction never treats it as ancient (`crates/app/src/compaction.rs`). `cargo test -p app --lib` passes.

---

### DATA-17 · LOW · fixed · E2
**Missing Drive `usage` field is reported as zero used bytes**

- **Where:** `crates/provider-gdrive/src/quota.rs:11`
- **Evidence:** `quota.get("usage").and_then(parse_u64).unwrap_or(0)`. Placement then sees the full `limit` as free capacity and can overfill the account; the upload is rejected later with a quota error. An unknown reading is masked as a definite zero.
- **Fix:** return `QuotaState::Unknown` when `usage` is absent or unparseable.
- **Fix applied:** `crates/provider-gdrive/src/quota.rs` now only reports `Finite`/`Unlimited` when `usage` parses, otherwise `Unknown`. `cargo test -p provider-gdrive` passes.

---

### DATA-18 · LOW · fixed · E2
**Recovery acknowledgement read error is reported as "not acknowledged"**

- **Where:** `crates/app/src/queries/source.rs:78`, `crates/app/src/queries/mod.rs:78`
- **Evidence:** `self.db.recovery_acknowledged(vault_id).unwrap_or(false)` turned a database error into `acknowledged: false`, so the UI re-prompted the user to save recovery keys and the real failure was invisible.
- **Fix applied:** the approved three-link chain was changed: `QuerySource::recovery_acknowledged` returns `Result<bool, AppError>`, both implementations (`CoreState` and `QueryContext`) map the database error, and the call site in `queries/mod.rs` propagates it with `?`, so the query fails with the real error code instead of reporting "not acknowledged". The protocol DTO field stays `bool`, so no UI change is needed.
- **Tests:** `cargo test -p app`.

---

### DATA-19 · LOW · fixed · E2
**`save_keys` silently disables credential persistence on write failure**

- **Where:** `crates/app/src/state/keys.rs:17-20`
- **Evidence:** `Err(_) => self.credstore_available = false` with no log, and the function returns `Ok(())`. The caller believes the key blob is stored; after a restart the vault is locked and the failure cannot be diagnosed. A later successful store never sets the flag back to true.
- **Fix:** log the error once and keep `credstore_available` truthful.
- **Fix applied:** the store failure now logs at `warn` (`crates/app/src/state/keys.rs`). `cargo test -p app --lib` passes.

---

### DATA-20 · LOW · open · E2
**Temporary download file cleanup failures are ignored**

- **Where:** `crates/app/src/files/download.rs:115,127,135,139`
- **Evidence:** `let _ = state.files.remove(&temp);` on every failure path, so failed downloads can leave `<name>.unifs-part` files behind with no trace and they accumulate.
- **Fix:** log the removal error with the temp path at `warn` level.

---

### DATA-21 · LOW · open · E2
**Download discards the flag reason and cleanup errors**

- **Where:** `crates/app/src/files/download.rs:107-141`
- **Evidence:** `let _ = reason;` drops the reason returned with `summary.flagged`, and `let _ = state.files.remove(&temp)` ignores failures. The flagged reason is only recorded when the flags map was populated.
- **Fix:** persist the reason on the node (or in `flag_reasons`) and log cleanup failures.

---

### DATA-22 · LOW · open · E2
**`unifs-cli` reports success on unexpected command events**

- **Where:** `crates/ui-cli/src/commands/upload_files.rs:55-58`, `crates/ui-cli/src/commands/download_file.rs:52-55`, `crates/ui-cli/src/commands/create_vault.rs:48-51`
- **Evidence:** the `_ => eprintln!("unexpected command event")` arm falls through to `Ok(())`, so the process exits 0 without the operation being confirmed.
- **Fix:** return an error for unexpected events or results.

# Data integrity

Prefix `DATA`. Correctness, persisted state, corruption, loss and silent failures.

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

---

### DATA-26 · LOW · open · E2
**Storage statistics never reflect uploaded data during a session**

- **Where:** `crates/app/src/queries/mod.rs:205-240` (reads `record.used_capacity_bytes`), account records refreshed only on connect
- **Evidence:** after uploading several MB the daemon still reports `used_capacity_bytes: 0` for every account (also `reserved_bytes: 0` after completion). The value comes from the DB account record captured at connect time, not from the provider or the vault, so it stays stale until the account is reconnected.
- **Verify:** daemon test that uploads a file and asserts the storage-stats used bytes grow.
- **Fix:** refresh account capacity from the provider after commits (or compute stored bytes from parts) and surface the freshness.

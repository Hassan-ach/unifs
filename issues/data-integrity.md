# Data integrity

Prefix `DATA`. Correctness, persisted state, corruption, loss and silent failures.

---

### DATA-03 · MEDIUM · partial · E2
**Commit resolution can delete parts of a change record that later wins**

- **Where:** `crates/app/src/files/upload.rs:223-275`, `crates/app/src/recovery/upload.rs:30-73`
- **Evidence:** when `commit_ops_for_upload` fails, `resolve_upload_commit` lists change records. If the just-uploaded record is not visible yet it returns `Absent`, and the caller deletes every unreferenced part and aborts the journal. The record object itself is not deleted. If the record later becomes visible and wins, it contains `PartsSet` + `NodeUpdated(Complete)` pointing at parts that were just deleted, so the file becomes permanently undownloadable on every device that applies it.
- **Docs:** `docs/src/concepts/sync-protocol.md:263` and `docs/src/flows/upload.md:118` document the two halves separately; the interaction is not addressed.
- **Verify:** test with a lagging listing (record absent on the first list, visible on the second) and assert the parts survive.
- **Fix:** re-list with bounded backoff before deciding, or leave parts and journal in `VaultCommitInFlight` for `recover_interrupted` (which already resolves this state correctly), deleting only once a later listing proves the record lost or absent.
- **Remaining (2026-12-20):** the parts are no longer deleted, so a later-winning record stays downloadable. The command still reports a failure for a record that may later win (BOOK-09), and the orphan collector must keep its safety window when it is wired.

---

### DATA-08 · MEDIUM · open · E2
**`disconnect` commits state before deleting the credential**

- **Where:** `crates/app/src/accounts/removal.rs:16-48`
- **Evidence:** the account is marked `Disconnected` in the vault/DB (`:30`), the provider is revoked best-effort, and only then is the credential deleted (`:38`). If the credstore delete fails, the command returns an error while the DB says disconnected; the in-memory `AccountRuntime` keeps its provider (updated only after the delete) and the token remains in the keyring.
- **Fix:** delete and verify the credential before committing the status change (restoring it on commit failure, as `finish_removal` already does), or always update runtime state and report the cleanup failure as a warning.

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

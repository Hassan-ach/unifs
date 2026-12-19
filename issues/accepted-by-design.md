# Accepted by design

Prefix `DESIGN` for accepted limitations (status `accepted`, not counted as issues), and `BOOK` for limitations documented only in the `docs/` book, where the disposition still needs a decision. The `DESIGN` entries were consolidated here from the former root `KNOWN_ISSUES.md`.

> Paths marked with `†` were quoted from the former root `KNOWN_ISSUES.md` and have drifted after module splits (`crates/app/src/vault_create.rs` is now `vault_create/`). See DOC-08.

---

## 1. Accepted by design

### DESIGN-01 · accepted · E2
**Envelope rollback to an older but genuine revision is not rejected.** A header/name revision mismatch is now rejected (`crates/vault/src/names.rs`), and the highest-seen revision is persisted and warned about (`crates/app/src/envelope_guard.rs`), but selection still accepts a lower genuine envelope (`sync::select_envelope`, e.g. `crates/app/src/vault_recovery/unlock.rs`).

### DESIGN-02 · accepted · E2
**The File Key is not rotated.** An exposed File Key stays valid, and old vault snapshots remain readable with the old Vault Key. Confirmed: `crates/app/src/vault_rotation/rotate.rs:144,205` copy `keys.file_keys()` unchanged into dual and single envelopes.

### DESIGN-03 · accepted · E2
**Recovery-key one-time use is enforced by deleting copies, not cryptographically.** Confirmation now prunes every copy outside the confirmed set on Master and Backup (`crates/app/src/vault_recovery/keys.rs`), and a confirmed replacement can no longer be rolled back, but a used copy can still persist in provider history or trash until deletion happens.

### DESIGN-04 · accepted · E3
**Password plus all five recovery keys lost means the vault and encrypted files are permanently unrecoverable.** Design statement, consistent with the key-sealed envelope.

### DESIGN-05 · accepted · E3
**Losing the master account without a backup location loses the vault, envelope and recovery copies.** Design statement.

### DESIGN-06 · accepted · E3
**Externally modified or deleted files are detected and flagged, but no automatic resolution is defined.** Changes are noticed only when the file is used; there are no scheduled integrity checks. Design statement.

### DESIGN-07 · accepted · E2
**There is no redundancy across accounts.** Losing an account can lose the files stored in it. Five recovery copies exist (`crates/app/src/vault_create.rs:122-128`†, `set_recovery_present(5)` at `:262`†) but they are key copies, not redundant vault copies.

### DESIGN-08 · accepted · E3
**Unencrypted files expose their contents to the provider; split files cannot be opened directly in the provider; cloud objects cannot be found by their real name.** Design statement.

### DESIGN-09 · accepted · E2
**Providers can observe object sizes, timing and traffic patterns, and can see that five recovery copies exist** (`crates/app/src/vault_create.rs:122-128`†).

### DESIGN-10 · accepted · E3
**A compromised unlocked device is out of scope.** Design statement.

### DESIGN-11 · accepted · E2
**Snapshot size grows with inline thumbnails**, so libraries with many inline thumbnails grow the snapshot. The field exists on `NodeRecord`; encoding is now bounded by a 32 MiB inline-thumbnail budget that drops the excess with a warning (`crates/vault/src/thumbnail_budget.rs`), but the snapshot still grows up to that budget. (Memory impact of the same field is measured-by-analysis in MEM-02.)

### DESIGN-12 · accepted · E3
**Delete is permanent; there is no recycle bin.** Design statement.

### DESIGN-13 · accepted · E2
**The OAuth client ID is fixed for the life of the account/build, but configurable rather than hard-coded:** `config.toml.example:56-57` and the parsing in `crates/app/src/config_file.rs`.

### DESIGN-14 · accepted · E2
**Encrypted partial reads cannot detect damage in segments that were not fetched**; those are checked on later accesses. Consistent with `crates/crypto/src/container/streaming.rs:102-128`, which processes only pushed segments.

### DESIGN-15 · accepted · E2
**The dev mock uses direct filesystem I/O** (`crates/provider-local/src/persist/mod.rs:44-47`). Accepted while dev-only.

### DESIGN-17 · accepted · E2
**Create folder, rename and move have no encryption override** because those protocol commands carry no encryption field (`crates/protocol/src/command.rs:24-26`).

---

## 2. Documented in the book, not in the accepted list above

These are described in `docs/` as known limitations but were neither in the former root list nor in the accepted list above. Disposition is undecided: each should either be promoted into a category file as a known issue, accepted here, or fixed.

| ID | Limitation | Where documented | Code | Disposition |
|---|---|---|---|---|
| BOOK-03 | Storage rollback errors are swallowed | `docs/src/concepts/operation-journals.md:154` | `crates/storage/src/upload/pieces.rs:169-184` | Overlaps DATA-14; the journal-save error is not covered by the doc |
| BOOK-04 | Removing the master account with parts stored on it is not allowed | `docs/src/flows/account-removal.md:121` | `crates/app/src/master_move.rs` | Likely accept |
| BOOK-06 | Envelope download aborts discovery | `docs/src/flows/unlock.md:85` | `crates/app/src/vault_recovery/copies.rs` | Likely accept |
| BOOK-07 | Launch-restore has a late-winner blind spot | `docs/src/flows/sync-poll-and-conflict.md:120` | `crates/app/src/sync_flow.rs` | Review |
| BOOK-08 | Download journals are not persisted | `docs/src/data-layout.md:235` | `crates/storage/src/download` | Likely accept |
| BOOK-09 | A not-yet-visible record can become visible and win later while the user saw a failure | `docs/src/concepts/sync-protocol.md:263` | `crates/app/src/files/upload.rs` | Partly addressed: uncommitted parts are kept and the pending node is swept, so the winner stays downloadable; the user can still be told about a failure for a record that later wins |

# Code quality

Prefix `CQ`. Contracts, lint gaps, dead code and maintainability.

---

### CQ-01 · MEDIUM · open · E2
**wasm-only client uses `.unwrap()` on mutex locks, hidden from CI**

- **Where:** `crates/ipc/src/browser_client.rs:188,206,228,235`
- **Evidence:** violates the workspace `unwrap_used = "deny"` lint; it passes only because the wasm32 target is not linted in CI. A poisoned lock panics the web client.
- **Fix:** map poisoning to `IpcdError::Protocol` as the native client does, or use `parking_lot`.

---

### CQ-03 · LOW · open · E2
**Duplicated magic constants that can drift**

- **Where:** segment-size ceiling 16 MiB in `crates/crypto/src/container/mod.rs:13`, `crates/types/src/config.rs:47`, `crates/types/src/vault_op.rs:176`; Argon2 bounds duplicated in `crates/support/src/config/fields.rs:70-112` and hard-coded again in `argon2_bounds` at `crates/support/src/config/mod.rs:198-200` (the `_config` argument is ignored).
- **Fix:** one source of truth per constant.

---

### CQ-04 · LOW · open · E2
**Dead retry-revision fields in sync**

- **Where:** `crates/sync/src/envelope.rs:72-84`, `crates/sync/src/revision.rs:63-75`
- **Evidence:** `retry_revision` is computed but no caller consumes it.
- **Fix:** wire it into the retry loop or remove it.

---

### CQ-05 · LOW · open · E2
**CBOR canonical ordering deviates from RFC 8949 for mixed/length-varying keys**

- **Where:** `crates/vault/src/cbor.rs:54-59`
- **Evidence:** text keys are sorted by raw bytes while other keys are sorted by encoded bytes. Self-consistent, but not interoperable with standard deterministic CBOR.
- **Fix:** sort by encoded key bytes everywhere.

---

### CQ-06 · LOW · open · E2
**Upload checksum verification is skipped when the provider reports none**

- **Where:** `crates/storage/src/verify.rs:121-126`
- **Evidence:** only the size is checked in that case, silently. Defensible, but the weaker guarantee is invisible.
- **Fix:** log or flag the reduced verification level.

---

### CQ-07 · LOW · open · E2
**Cancellation flags are decorative in transfer retry loops**

- **Where:** `crates/storage/src/upload/pieces.rs:73`, `crates/storage/src/download/retry.rs:63`
- **Evidence:** fresh `CancelFlag::new()` values are never connected to the user's cancel flag, so cancellation only takes effect between retries, never mid-transfer.
- **Fix:** thread the real operation cancel flag into the retry helpers.
- **Note:** `docs/src/concepts/transport.md:83` documents that retry delays ignore `CancelRetry`; this is the same family of limitation, not fully covered.

---

### CQ-08 · LOW · open · E2
**Folder-listing race in the file browser**

- **Where:** `crates/ui-nsh/src/components/file_browser/actions.rs:59-77`
- **Evidence:** `load_folder` spawns a query and writes `entries` when it returns, with no generation token (unlike the search path at `:35-57`). Rapid navigation can display the previous folder's listing under the new folder's breadcrumb.
- **Fix:** use the same generation-token pattern as `run_search`.

---

### CQ-09 · LOW · open · E1
**User-input mistakes are reported with `kind=Bug`**

- **Where:** `crates/vfs/src` (root protection, parent checks), surfaced via `vfs.node.root_protected`, `vfs.parent.not_folder`
- **Evidence:** deleting the root node returns `vfs.node.root_protected kind=Bug`, moving a folder into a file and resolving a path through a file return `vfs.parent.not_folder kind=Bug`. These are user actions the app should reject with `UserActionRequired` (or `Conflict`), not internal bugs; `Bug` tells clients and users to report a defect.
- **Verify:** protocol test asserting the kind for each of the three cases.
- **Fix:** map these VFS errors to a user-facing kind.

---

### CQ-10 · LOW · open · E2
**Recovery confirmation and acknowledgement disagree on idempotence**

- **Where:** `crates/app/src/vault_recovery/keys.rs:66-72` (confirm), `crates/app/src/vault_recovery/keys.rs:118-125` (acknowledge)
- **Evidence:** `ConfirmRecoveryKeysSaved` with no pending replacement returns `app.operation.not_found`, while `AcknowledgeRecoveryKeys` with nothing to acknowledge returns `RecoveryKeysAcknowledged` successfully. Both are bookkeeping commands; one errors, one is a no-op.
- **Fix:** make both idempotent (or both strict) and document which.

---

### CQ-11 · LOW · open · E1
**`connect-account gdrive` suggests a CLI feature that does not exist**

- **Where:** `crates/ui-cli/src/commands/connect_account.rs:47-56`
- **Evidence:** on `app.provider.unsupported` the message says `cargo build -p ui-cli --features local-provider`, but `ui-cli` has no such feature (`crates/ui-cli/Cargo.toml`); the provider is a daemon feature (`daemon/dev-local-provider`). Following the hint fails.
- **Fix:** point at the daemon feature, or just report that the requested provider is not configured in the running daemon.

---

### CQ-12 · LOW · open · E1
**`create-folder` takes the parent positionally while `upload-files` uses `--parent`**

- **Where:** `crates/ui-cli/src/cli.rs:89-94` versus `:77-82`
- **Evidence:** `create-folder Docs Sub` works, `create-folder Sub --parent Docs` is rejected by clap with a usage error, while `upload-files ... --parent Docs` is the documented form. The inconsistency is a common source of user error.
- **Fix:** support `--parent` on both (keeping the positional as an alias if desired).

---

### CQ-13 · LOW · open · E1
**Uploading a directory reports a generic transient read error**

- **Where:** `crates/app/src/files/upload.rs` (path read), `crates/ui-cli/src/commands/upload_files.rs`
- **Evidence:** `upload-files <dir>` returns `app.file.read kind=Transient`, which reads like a temporary I/O problem; it is a permanent user error (the CLI uploads files only).
- **Fix:** detect directories and return a clear error, or implement recursive upload.

---

### CQ-14 · LOW · open · E1
**Download silently overwrites the destination file**

- **Where:** `crates/app/src/files/download.rs`, `crates/ui-cli/src/commands/download_file.rs`
- **Evidence:** downloading to an existing path replaces it with no confirmation or flag, so a mistyped destination destroys local data.
- **Fix:** refuse to overwrite unless `--force` is passed, or write next to it with a suffix.

---

### KNOWN-01 · MEDIUM · known · E2
**Implementation functions remain far above a reviewable size**

- **Where:** `crates/app/src/vault_rotation/rotate.rs:34` (`rotate_inner` ~275 lines), `crates/app/src/vault_recovery/unlock.rs:16` (`prepare_recovery_unlock` 86), `crates/app/src/vault_recovery/password.rs:11` (`change_password` 80), `crates/app/src/vault_rebuild.rs:136` (`prepare_rebuild` 79)
- **Evidence:** the file-size and command-facade cleanup did not split these phase implementations.
- **Verify:** `cargo clippy` does not flag them; the check is review-time line counts.
- **Fix:** extract phases into named steps with tests per step; no behavior change needed.

---

### KNOWN-02 · LOW · known · E2
**Mock state writes on any mutable borrow and blocks other threads during I/O**

- **Where:** `crates/provider-local/src/state.rs:311-316` (`dirty = true` on every `DerefMut`), `:320+` (`Drop` does filesystem I/O while `StateGuard` still owns the `MutexGuard` declared at `:293`)
- **Evidence:** a mutable borrow that changes nothing triggers a full encode-and-rename; the persist happens under the lock.
- **Fix:** set `dirty` explicitly at mutation sites (or snapshot and compare before writing), and drop the guard before I/O.
- **Still present:** yes (re-confirmed by the memory audit).

---

### KNOWN-03 · LOW · known · E2
**Test crates use broad lint allowances**

- **Where:** `crates/app/tests/bootstrap_onboarding.rs:2`, `bootstrap_removal.rs:2`, `bootstrap_restart_reconnect.rs:2` (`#![allow(dead_code, unused_imports)]`); `crates/app/tests/common/mod.rs:2`, `connect_rollback.rs:2`, `crates/protocol/tests/common/mod.rs:1`, `crates/provider-gdrive/tests/common/mod.rs:1`, `crates/crypto/tests/fixtures/mod.rs:1`, `crates/media/tests/common/mod.rs:1`, `crates/vault/tests/fixtures/mod.rs:1`, `crates/db/tests/fixtures/mod.rs:1` (`#![allow(dead_code)]`)
- **Evidence:** unused helpers in shared test modules are hidden and the lint signal is weakened; other test allowances are narrow clippy allows.
- **Fix:** narrow or remove where possible.
- **Still present:** yes.

---

### KNOWN-04 · LOW · known · E2
**Rotation convergence limit is hard-coded**

- **Where:** `crates/app/src/vault_rotation/snapshot.rs:12` (`MAX_ROTATION_CONVERGENCE: u32 = 8`), used at `:96`
- **Evidence:** named const rather than an inline literal, but still not configuration-driven.
- **Fix:** move it into `AppConfig` with validation.
- **Still present:** yes.

---

### KNOWN-05 · LOW · known · E2
**HTTP-date form of `Retry-After` is ignored**

- **Where:** `crates/provider-gdrive/src/error_map.rs:46-53` (parses only `text.trim().parse::<u64>()`), `:83` (`storageQuotaExceeded` drops retry-after)
- **Evidence:** an RFC 7231 HTTP-date value is silently dropped, so the retry delay is lost.
- **Verify:** unit test feeding an HTTP-date `Retry-After` and asserting the parsed delay; today it is `None`.
- **Fix:** parse both forms with an HTTP-date parser.
- **Still present:** yes.

---

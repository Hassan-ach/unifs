# Code quality

Prefix `CQ`. Contracts, lint gaps, dead code and maintainability. The broad test-module lint allowances are already tracked in `KNOWN_ISSUES.md` #8 (see [known-issues.md](known-issues.md)).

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

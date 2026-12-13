# Unifs — Known Issues (codebase-verified)

Every entry below is checked against the current source tree. `KNOWN_ISSUES.md` lists active issues and active limitations only; when an entry is fixed or a limitation is resolved, it is deleted rather than archived here. Locations are current source files and line numbers only.

Accepted-by-design limitations are listed separately and are **not** counted as issues.

**Count: 13 open issues** (1 medium maintainability, 12 low).

---

## 1. Open issues

### Medium

**1. Implementation functions remain far above a reviewable size**

- `crates/app/src/vault_rotation.rs:140-421` — `rotate_inner` is 282 lines
- `crates/app/src/vault_create.rs:86-277` — `prepare_fresh_vault` is 193 lines (also carries `#[allow(clippy::too_many_arguments)]` at `:86`)
- `crates/app/src/vault_recovery.rs:284-369` — `prepare_recovery_unlock` is 86 lines
- `crates/app/src/vault_recovery.rs:93-172` — `change_password` is 80 lines
- `crates/app/src/vault_rebuild.rs:138-216` — `prepare_rebuild` is 79 lines

Impact: these phase implementations are hard to review and reason about; the file-size and command-facade cleanup did not split them. No behavior change is needed to fix.

### Low

**2. Failed vault object cleanup errors are discarded** — `crates/app/src/vault_create.rs:76,79` (in `upload_fresh_vault`) and `:276,279` (in `prepare_fresh_vault`) use `let _ = store.delete(object).await`. If cleanup fails after a failed vault creation/rebuild, orphaned vault and recovery objects remain with no diagnostic. Log the cleanup error. The cleanup in `crates/app/src/compaction.rs:97,104` correctly uses `?` and is not affected.

**4. Mock state writes on any mutable borrow and blocks other threads during I/O** — `crates/provider-local/src/state.rs:311-316` sets `dirty = true` on every `DerefMut`, so a mutable borrow that changes nothing triggers a full encode-and-rename. `Drop` at `:318-348` performs filesystem I/O while `StateGuard` still owns the `MutexGuard` declared at `:293`. Set `dirty` explicitly at mutation sites, or snapshot and compare before writing.

**5. Display identifier comparison normalizes twice and uses lowercase, not full case folding** — `crates/app/src/accounts/mod.rs:54-56` computes `normalize_nfc(&normalize_nfc(x).to_lowercase())` on both operands. The inner normalization is redundant, and `to_lowercase()` is not full Unicode case folding (for example ß/Σ), so some distinct identifiers may compare differently than intended. The test at `crates/app/src/accounts/tests.rs:126-128` pins the current behavior.

**7. Desktop restart test asserts between in-app cleanup and temp-dir cleanup** — `crates/desktop/src/tests.rs:205-268` runs the final `assert_eq!`: it comes after the in-app `RemoveAccount` cleanup, but before `drop(relaunched)` and `remove_dir_all(base)`. A failed assertion therefore leaks the temporary directory. Move the assertion before `RemoveAccount`, or guard the cleanup.

**8. Test crates use broad lint allowances** — `crates/app/tests/bootstrap_onboarding.rs:2`, `bootstrap_removal.rs:2`, and `bootstrap_restart_reconnect.rs:2` use `#![allow(dead_code, unused_imports)]`; `crates/app/tests/common/mod.rs:2`, `connect_rollback.rs:2`, `crates/protocol/tests/common/mod.rs:1`, `crates/provider-gdrive/tests/common/mod.rs:1`, `crates/crypto/tests/fixtures/mod.rs:1`, `crates/media/tests/common/mod.rs:1`, `crates/vault/tests/fixtures/mod.rs:1`, `crates/db/tests/fixtures/mod.rs:1`, and `crates/ui-gpui/src/testing.rs:1` use `#![allow(dead_code)]`. Unused helpers in shared test modules are hidden and the lint signal is weakened. Most other test allowances are narrow clippy allows and are not affected. Narrow or remove where possible.

**9. Rotation convergence limit is hard-coded** — `crates/app/src/vault_rotation.rs:25` defines `MAX_ROTATION_CONVERGENCE: u32 = 8`, used at `:109`. It is a named const rather than an inline literal, but still hard-coded rather than configuration-driven.

**10. HTTP-date form of `Retry-After` is ignored** — `crates/provider-gdrive/src/error_map.rs:46-53` parses the header only with `text.trim().parse::<u64>()`; an RFC 7231 HTTP-date value is dropped, so the retry delay is lost. Related: `storageQuotaExceeded` drops retry-after at `:83`.

**11. `drain()` reads and encodes the entire oversized source suffix before failing** — `crates/storage/src/upload/feed.rs:87-96` loops `read_more()` until `finished`; the encoding happens in `read_more` at `:39-66`, one `read_size` chunk per call. `drain` accumulates into `pending` through EOF and only then reports `InvalidLayout`, so work on the whole remaining source is completed before the size failure is surfaced.

**12. Download appends a chunk before checking `max_bytes`** — `crates/app/src/objects.rs:192-210` extends the buffer at `:205` and checks `bytes.len() > max_bytes` at `:206`, returning `AppError::VaultCorrupt`. With `READ_CHUNK = 8 MiB` (`:15`), the overrun is bounded to 8 MiB but is still avoidable. This is in `app::download_object`; the gdrive body caps `want = remaining.min(max_len)` at `crates/provider-gdrive/src/download.rs:42`.

**13. Container `split_off` copies the remaining buffer for every complete segment** — `crates/crypto/src/container/streaming.rs:47` (encoder `push`) and `:112,121` (decoder `push`) call `split_off` on each iteration, copying all remaining bytes each time. Work within one push/fill is quadratic in the number of segments. The header `split_off` at `:112` is one-time and unrelated.

**14. Poisoned DB lock in query path reports the wrong error code** — `crates/app/src/queries/source.rs:135` (`QueryContext::with_db`) maps a poisoned lock to `AppError::InvalidErrorCode`, which renders as `app.error.code_invalid` (`crates/app/src/error.rs:174`), while the unavailable-database code is `app.database.unavailable` (`:136`). Other query locks already map correctly at `crates/app/src/queries/source.rs:160,165`; the existing test at `crates/app/src/queries/tests.rs:6-22` covers only `session_state`, not `with_db`. Related: the registry lock at `crates/app/src/ops.rs:71` still maps to `InvalidErrorCode`, while the DB lock at `crates/app/src/ops.rs:80` is correct.

**15. The builder does not check that the database flavor matches the provider identity** — `crates/app/src/builder/mod.rs:110` accepts `with_local_database(true)` with any factory. The dev composition root pairs a Local-identified factory with the local database (`crates/desktop/src/dev_local.rs:72`), but a fresh local DB paired with a Gdrive-identified factory — or a cloud DB with a Local factory — fails later as a generic DB constraint error rather than `app.provider.unsupported`. A build-time guard would make the strict profiles explicit.

---

## 2. Accepted by design — not counted as issues

These describe deliberate product behavior or externally observable properties and are not defects. Items marked "design statement" are recorded as product intent rather than independently testable code facts.

- Envelope rollback to an older but genuine revision is not detected. (Design statement; selection uses `sync::select_envelope`, for example `crates/app/src/vault_recovery.rs:325`.)
- The File Key cannot be rotated in this release; an exposed File Key stays valid, and old vault snapshots remain readable with the old Vault Key. Confirmed: `crates/app/src/vault_rotation.rs:249-252,310-313` copy `keys.file_keys()` unchanged into dual and single envelopes.
- Recovery-key one-time use is enforced by deleting copies, not by cryptography. The deletion is deferred to confirmation: `crates/app/src/vault_recovery.rs:252-255` deletes only `previous_lookups` after `new_copies_uploaded`; a used copy can persist in provider history or trash until then.
- Password plus all five recovery keys lost means the vault and encrypted files are permanently unrecoverable. (Design statement; consistent with the key-sealed envelope.)
- Losing the master account without a backup location loses the vault, envelope and recovery copies. (Design statement.)
- Externally modified or deleted files are detected and flagged, but no automatic resolution is defined; changes are noticed only when the file is used, as there are no scheduled integrity checks. (Design statement.)
- No redundancy in the first release; losing an account can lose the files stored in it. Five recovery copies exist (`crates/app/src/vault_create.rs:122-128`, `set_recovery_present(5)` at `:262`) but are key copies, not redundant vault copies.
- Unencrypted files expose their contents to the provider; split files cannot be opened directly in the provider, and cloud objects cannot be found by their real name. (Design statement.)
- Providers can observe object sizes, timing and traffic patterns, and can see that five recovery copies exist (`crates/app/src/vault_create.rs:122-128`).
- A compromised unlocked device is out of scope. (Design statement.)
- Snapshot size grows with inline thumbnails, so the first release targets modest libraries. The `inline_thumbnail` field exists on `NodeRecord` (`crates/app/src/vault_create.rs:148`); exact growth is not measured.
- Delete is permanent; there is no recycle bin. (Design statement.)
- The OAuth client ID is fixed for the life of the account/build, but it is configurable rather than hard-coded: `config.toml.example:56-58` and the parsing in `crates/app/src/config_file.rs`.
- Encrypted partial reads cannot detect damage in segments that were not fetched; those are checked on later accesses. Consistent with the decoder at `crates/crypto/src/container/streaming.rs:102-128`, which processes only pushed segments.
- The dev mock uses direct filesystem I/O (`crates/provider-local/src/persist/mod.rs:44-47`). It is accepted while dev-only, and release builds refuse to enable the `dev-local-provider` feature (`crates/desktop/src/main.rs:3-7`).
- UI gaps: no file timestamps, flagged-files list is session-only, no vault export/import, no password-at-every-launch control in the UI, no device identifier in session info, single window with no tray/background mode, and configuration warnings go to stderr (`crates/desktop/src/main.rs:94-101`, `crates/desktop/src/main.rs:102-106`). `password_at_launch` exists in the protocol DTO (`crates/protocol/src/dto.rs:115`) and query (`crates/app/src/queries/mod.rs:246`) but is not surfaced as a UI setting.
- Upload encryption is chosen per batch before the command (`crates/ui-gpui/src/shell/transfers.rs:199-265`). Create folder, rename and move have no encryption override because those protocol commands carry no encryption field (`crates/protocol/src/command.rs:24-26`).
- Native window close and the Linux title-bar close button are wired through one policy (`crates/ui-gpui/src/shell/close.rs:66`, `crates/ui-gpui/src/shell/mod.rs:306`), but headless tests can only invoke the policy directly; the real button remains part of manual testing.

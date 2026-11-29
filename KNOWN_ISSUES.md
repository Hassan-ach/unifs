# Unifs — Known Issues (codebase-verified)

Every entry below was checked against the source in this tree at `HEAD 630536f`, after the crate-prefix rename. The earlier HIGH maintainability findings about `vault_flow.rs` were resolved by the modularization completed through `052e134`; the remaining size issue concerns the implementation functions that were moved into dedicated modules. Locations are current source files and line numbers only.

Accepted-by-design limitations are listed separately and are **not** counted as issues.

**Count: 15 open issues** (1 medium maintainability, 14 low).

---

## 1. Open issues

### Medium

**1. Implementation functions remain far above a reviewable size**

- `crates/app/src/vault_rotation.rs:140-421` — `rotate_inner` is 282 lines
- `crates/app/src/vault_create.rs:85-277` — `prepare_fresh_vault` is 193 lines (also carries `#[allow(clippy::too_many_arguments)]` at `:84`)
- `crates/app/src/vault_recovery.rs:281-366` — `prepare_recovery_unlock` is 86 lines
- `crates/app/src/vault_recovery.rs:93-172` — `change_password` is 80 lines
- `crates/app/src/vault_rebuild.rs:138-216` — `prepare_rebuild` is 79 lines

Impact: these phase implementations are hard to review and reason about; the file-size and command-facade cleanup did not split them. No behavior change is needed to fix.

### Low

**2. Failed vault object cleanup errors are discarded** — `crates/app/src/vault_create.rs:74,77` (in `upload_fresh_vault`) and `:270,273` (in `prepare_fresh_vault`) use `let _ = store.delete(object).await`. If cleanup fails after a failed vault creation/rebuild, orphaned vault and recovery objects remain with no diagnostic. Log the cleanup error. The cleanup in `crates/app/src/compaction.rs:97,104` correctly uses `?` and is not affected.

**3. Mock state decoder accepts trailing bytes** — `crates/provider-local/src/persist.rs:201-222` validates magic, version, truncation, account uniqueness and counter bounds, but never checks that the reader is fully consumed. The caller at `crates/provider-local/src/factory.rs:104-118` adds no such check. A corrupt or appended state file is treated as valid. `crates/provider-local/tests/persistence.rs:192` covers trailing bytes only for an unknown version. Dev-only persisted format, so risk is low. Fixing it changes a persisted-format acceptance rule and needs a compatibility test.

**4. Mock state writes on any mutable borrow and blocks other threads during I/O** — `crates/provider-local/src/state.rs:310-315` sets `dirty = true` on every `DerefMut`, so a mutable borrow that changes nothing triggers a full encode-and-rename. `Drop` at `:317-329` onward performs filesystem I/O while `StateGuard` still owns the `MutexGuard` declared at `:292`. Set `dirty` explicitly at mutation sites, or snapshot and compare before writing.

**5. Display identifier comparison normalizes twice and uses lowercase, not full case folding** — `crates/app/src/accounts.rs:53-54` computes `normalize_nfc(&normalize_nfc(x).to_lowercase())` on both operands. The inner normalization is redundant, and `to_lowercase()` is not full Unicode case folding (for example ß/Σ), so some distinct identifiers may compare differently than intended. The test at `crates/app/src/accounts.rs:616` pins the current behavior.

**6. Mock config comment is misleading** — `config.toml.example:60-62` says the `[mock]` values are "ignored in normal builds", but `mock_authorize_delay` is parsed and range-validated in all builds and bad values emit `support.config.*` warnings (`crates/app/src/config_file.rs:187,191-201`). Only its use is behind `dev-mock-provider` (`crates/desktop/src/main.rs:143-156`). Reword to "unused (but validated) in normal builds".

**7. Desktop restart test asserts between in-app cleanup and temp-dir cleanup** — `crates/desktop/src/main.rs:438-457` runs the final `assert_eq!` at `:452-455`: it comes after the in-app `RemoveAccount` cleanup at `:444-447`, but before `drop(relaunched)` and `remove_dir_all(base)` at `:456-457`. A failed assertion therefore leaks the temporary directory. Move the assertion before `RemoveAccount`, or guard the cleanup.

**8. Test crates use broad lint allowances** — `crates/app/tests/bootstrap_onboarding.rs:2`, `bootstrap_removal.rs:2`, and `bootstrap_restart_reconnect.rs:2` use `#![allow(dead_code, unused_imports)]`; `crates/app/tests/common/mod.rs:2`, `connect_rollback.rs:2`, `crates/protocol/tests/common/mod.rs:1`, `crates/provider-gdrive/tests/common/mod.rs:1`, `crates/crypto/tests/fixtures/mod.rs:1`, `crates/media/tests/common/mod.rs:1`, `crates/vault/tests/fixtures/mod.rs:1`, `crates/db/tests/fixtures/mod.rs:1`, and `crates/ui-gpui/src/testing.rs:1` use `#![allow(dead_code)]`. Unused helpers in shared test modules are hidden and the lint signal is weakened. Most other test allowances are narrow clippy allows and are not affected. Narrow or remove where possible.

**9. Rotation convergence limit is hard-coded** — `crates/app/src/vault_rotation.rs:25` defines `MAX_ROTATION_CONVERGENCE: u32 = 8`, used at `:109`. It is a named const rather than an inline literal, but still hard-coded rather than configuration-driven.

**10. HTTP-date form of `Retry-After` is ignored** — `crates/provider-gdrive/src/error_map.rs:46-53` parses the header only with `text.trim().parse::<u64>()`; an RFC 7231 HTTP-date value is dropped, so the retry delay is lost. Related: `storageQuotaExceeded` drops retry-after at `:83`.

**11. `drain()` reads and encodes the entire oversized source suffix before failing** — `crates/storage/src/upload.rs:154-163` loops `read_more()` until `finished`; the encoding happens in `read_more` at `:106-121`, one `read_size` chunk per call. `drain` accumulates into `pending` through EOF and only then reports `InvalidLayout`, so work on the whole remaining source is completed before the size failure is surfaced.

**12. Download appends a chunk before checking `max_bytes`** — `crates/app/src/objects.rs:200-209` extends the buffer at `:205` and checks `bytes.len() > max_bytes` at `:206`, returning `AppError::VaultCorrupt`. With `READ_CHUNK = 8 MiB` (`:15`), the overrun is bounded to 8 MiB but is still avoidable. This is in `app::download_object`; the gdrive body caps `want = remaining.min(max_len)` at `crates/provider-gdrive/src/download.rs:42`.

**13. Container `split_off` copies the remaining buffer for every complete segment** — `crates/crypto/src/container.rs:399-400` (encoder `push`) and `:473-474` (decoder `push`) call `split_off` on each iteration, copying all remaining bytes each time. Work within one push/fill is quadratic in the number of segments. The header `split_off` at `:464` is one-time and unrelated.

**14. Poisoned DB lock in query path reports the wrong error code** — `crates/app/src/queries.rs:126` (`QueryContext::with_db`) maps a poisoned lock to `AppError::InvalidErrorCode`, which renders as `app.error.code_invalid` (`crates/app/src/error.rs:171`), while the unavailable-database code is `app.database.unavailable` (`:134`). Other query locks already map correctly at `crates/app/src/queries.rs:143,148`; the existing test at `:373-392` covers only `session_state`, not `with_db`. Related: the registry lock at `crates/app/src/ops.rs:75` still maps to `InvalidErrorCode`, while the DB lock at `crates/app/src/ops.rs:84` is correct.

**15. The dev profile still runs against the cloud database and the mock still advertises Google Drive** — `crates/app/src/builder.rs:108` adds `with_local_database`, and `crates/app/tests/local_provider.rs` exercises it, but no production caller enables it: `crates/desktop/src/main.rs:114-137` builds with the cloud database. `crates/provider-local/src/factory.rs:365` returns `ProviderId::Gdrive`, so a dev build still creates Gdrive-labelled accounts and cannot be used to exercise the local profile end to end. Local accounts are currently reachable only through test wrapper factories. The builder also does not check that `with_local_database` agrees with the installed factory identity; a fresh local DB paired with a Gdrive factory fails later as a generic DB constraint error rather than `app.provider.unsupported`. The feature/config rename and the local object-store rewrite are the remaining steps.

---

## 2. Accepted by design — not counted as issues

These describe deliberate product behavior or externally observable properties and are not defects. Items marked "design statement" are recorded as product intent rather than independently testable code facts.

- Envelope rollback to an older but genuine revision is not detected. (Design statement; selection uses `sync::select_envelope`, for example `crates/app/src/vault_recovery.rs:322`.)
- The File Key cannot be rotated in this release; an exposed File Key stays valid, and old vault snapshots remain readable with the old Vault Key. Confirmed: `crates/app/src/vault_rotation.rs:249-252,310-313` copy `keys.file_keys()` unchanged into dual and single envelopes.
- Recovery-key one-time use is enforced by deleting copies, not by cryptography. The deletion is deferred to confirmation: `crates/app/src/vault_recovery.rs:252-255` deletes only `previous_lookups` after `new_copies_uploaded`; a used copy can persist in provider history or trash until then.
- Password plus all five recovery keys lost means the vault and encrypted files are permanently unrecoverable. (Design statement; consistent with the key-sealed envelope.)
- Losing the master account without a backup location loses the vault, envelope and recovery copies. (Design statement.)
- Externally modified or deleted files are detected and flagged, but no automatic resolution is defined; changes are noticed only when the file is used, as there are no scheduled integrity checks. (Design statement.)
- No redundancy in the first release; losing an account can lose the files stored in it. Five recovery copies exist (`crates/app/src/vault_create.rs:122-128`, `set_recovery_present(5)` at `:256`) but are key copies, not redundant vault copies.
- Unencrypted files expose their contents to the provider; split files cannot be opened directly in the provider, and cloud objects cannot be found by their real name. (Design statement.)
- Providers can observe object sizes, timing and traffic patterns, and can see that five recovery copies exist (`crates/app/src/vault_create.rs:122-128`).
- A compromised unlocked device is out of scope. (Design statement.)
- Snapshot size grows with inline thumbnails, so the first release targets modest libraries. The `inline_thumbnail` field exists on `NodeRecord` (`crates/app/src/vault_create.rs:146`); exact growth is not measured.
- Delete is permanent; there is no recycle bin. (Design statement.)
- The OAuth client ID is fixed for the life of the account/build, but it is configurable rather than hard-coded: `config.toml.example:56-58` and the parsing in `crates/app/src/config_file.rs`.
- Encrypted partial reads cannot detect damage in segments that were not fetched; those are checked on later accesses. Consistent with the decoder at `crates/crypto/src/container.rs:454-479`, which processes only pushed segments.
- The dev mock uses direct filesystem I/O (`crates/provider-local/src/persist.rs:30-33`). It is accepted while dev-only, and release builds refuse to enable the `dev-mock-provider` feature (`crates/desktop/src/main.rs:3-7`).
- UI gaps: no file timestamps, flagged-files list is session-only, no vault export/import, no password-at-every-launch control in the UI, no device identifier in session info, no CLI options, single window with no tray/background mode, and configuration warnings go to stderr (`crates/desktop/src/main.rs:75-82,101-107,132-135`). `password_at_launch` exists in the protocol DTO (`crates/protocol/src/dto.rs:115`) and query (`crates/app/src/queries.rs:138-140`) but is not surfaced as a UI setting.

---

## 3. Already resolved — not listed as issues

Checked in the current source; these no longer reproduce as stated.

- Recovery confirmation deleting the only recovery set — `crates/app/src/vault_recovery.rs:252-255` accepts only `new_copies_uploaded`, verifies every new copy exists, and deletes only `previous_lookups`. Envelope cleanup is separate at `:143`.
- Mutation idempotency not durable — `crates/app/src/ops.rs:83-84` persists mutations through the DB/clock instead of swallowing failures.
- `storageQuotaExceeded` carrying a Retry-After — `crates/provider-gdrive/src/error_map.rs:83` uses `quota_exceeded(None)`; rate limits and daily limits keep their own mapping. See `crates/provider-gdrive/tests/error_kind_mapping.rs:107-115`.
- Unbounded command queue — `crates/app/src/builder.rs:187-188` uses `bounded` channels for commands and queries, consumed by `crates/app/src/dispatch.rs:51`. `crates/protocol/src/bus.rs:185` uses an unbounded channel only for global events.
- Forbidden delete mapping — `crates/provider-gdrive/src/error_map.rs:68-79` maps 401 to auth-expired and 403 to delete-not-found / not-found (`Delete → delete_not_found()` at `:71`).
- Download range plan discarded — `crates/provider-gdrive/src/provider.rs:350` uses `download_plan`, `:369` sets the Range header, and `:395` computes the skip.
- Applied upload journal decode errors ignored — `crates/app/src/commit.rs:147` propagates `journal_codec::decode` with `?`.
- Upload cleanup failures swallowed in local file handling — `crates/app/src/files.rs:519-548` warn-logs both orphan-part deletion and journal abort failures. Vault-object cleanup is still open as issue 2 above.
- Credential rotation fire-and-forget — `crates/app/src/vault_rotation.rs:411` now awaits `backup::mirror`; it no longer detaches the task, though the mirror `Result` is still discarded with `let _ =`.
- Development and normal profiles shared config and database paths — `crates/desktop/src/profile.rs:13-58` now selects profile-specific directories and `crates/desktop/src/main.rs:99-110` loads config and data from the selected profile.

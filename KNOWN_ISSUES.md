# Unifs — Known Issues (codebase-verified)

Every entry below was checked against the source in this tree at `HEAD 678c5eb` plus the current work unit, after the crate-prefix rename. The earlier HIGH maintainability findings about `vault_flow.rs` were resolved by the modularization completed through `052e134`; the remaining size issue concerns the implementation functions that were moved into dedicated modules. Locations are current source files and line numbers only.

Accepted-by-design limitations are listed separately and are **not** counted as issues.

**Count: 13 open issues** (1 medium maintainability, 12 low).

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

**4. Mock state writes on any mutable borrow and blocks other threads during I/O** — `crates/provider-local/src/state.rs:311-316` sets `dirty = true` on every `DerefMut`, so a mutable borrow that changes nothing triggers a full encode-and-rename. `Drop` at `:318-348` performs filesystem I/O while `StateGuard` still owns the `MutexGuard` declared at `:293`. Set `dirty` explicitly at mutation sites, or snapshot and compare before writing.

**5. Display identifier comparison normalizes twice and uses lowercase, not full case folding** — `crates/app/src/accounts.rs:53-54` computes `normalize_nfc(&normalize_nfc(x).to_lowercase())` on both operands. The inner normalization is redundant, and `to_lowercase()` is not full Unicode case folding (for example ß/Σ), so some distinct identifiers may compare differently than intended. The test at `crates/app/src/accounts.rs:616` pins the current behavior.

**7. Desktop restart test asserts between in-app cleanup and temp-dir cleanup** — `crates/desktop/src/main.rs:373-436` runs the final `assert_eq!` at `:430-433`: it comes after the in-app `RemoveAccount` cleanup at `:422-425`, but before `drop(relaunched)` and `remove_dir_all(base)` at `:434-435`. A failed assertion therefore leaks the temporary directory. Move the assertion before `RemoveAccount`, or guard the cleanup.

**8. Test crates use broad lint allowances** — `crates/app/tests/bootstrap_onboarding.rs:2`, `bootstrap_removal.rs:2`, and `bootstrap_restart_reconnect.rs:2` use `#![allow(dead_code, unused_imports)]`; `crates/app/tests/common/mod.rs:2`, `connect_rollback.rs:2`, `crates/protocol/tests/common/mod.rs:1`, `crates/provider-gdrive/tests/common/mod.rs:1`, `crates/crypto/tests/fixtures/mod.rs:1`, `crates/media/tests/common/mod.rs:1`, `crates/vault/tests/fixtures/mod.rs:1`, `crates/db/tests/fixtures/mod.rs:1`, and `crates/ui-gpui/src/testing.rs:1` use `#![allow(dead_code)]`. Unused helpers in shared test modules are hidden and the lint signal is weakened. Most other test allowances are narrow clippy allows and are not affected. Narrow or remove where possible.

**9. Rotation convergence limit is hard-coded** — `crates/app/src/vault_rotation.rs:25` defines `MAX_ROTATION_CONVERGENCE: u32 = 8`, used at `:109`. It is a named const rather than an inline literal, but still hard-coded rather than configuration-driven.

**10. HTTP-date form of `Retry-After` is ignored** — `crates/provider-gdrive/src/error_map.rs:46-53` parses the header only with `text.trim().parse::<u64>()`; an RFC 7231 HTTP-date value is dropped, so the retry delay is lost. Related: `storageQuotaExceeded` drops retry-after at `:83`.

**11. `drain()` reads and encodes the entire oversized source suffix before failing** — `crates/storage/src/upload.rs:154-163` loops `read_more()` until `finished`; the encoding happens in `read_more` at `:106-121`, one `read_size` chunk per call. `drain` accumulates into `pending` through EOF and only then reports `InvalidLayout`, so work on the whole remaining source is completed before the size failure is surfaced.

**12. Download appends a chunk before checking `max_bytes`** — `crates/app/src/objects.rs:200-209` extends the buffer at `:205` and checks `bytes.len() > max_bytes` at `:206`, returning `AppError::VaultCorrupt`. With `READ_CHUNK = 8 MiB` (`:15`), the overrun is bounded to 8 MiB but is still avoidable. This is in `app::download_object`; the gdrive body caps `want = remaining.min(max_len)` at `crates/provider-gdrive/src/download.rs:42`.

**13. Container `split_off` copies the remaining buffer for every complete segment** — `crates/crypto/src/container.rs:399-400` (encoder `push`) and `:473-474` (decoder `push`) call `split_off` on each iteration, copying all remaining bytes each time. Work within one push/fill is quadratic in the number of segments. The header `split_off` at `:464` is one-time and unrelated.

**14. Poisoned DB lock in query path reports the wrong error code** — `crates/app/src/queries.rs:126` (`QueryContext::with_db`) maps a poisoned lock to `AppError::InvalidErrorCode`, which renders as `app.error.code_invalid` (`crates/app/src/error.rs:171`), while the unavailable-database code is `app.database.unavailable` (`:134`). Other query locks already map correctly at `crates/app/src/queries.rs:143,148`; the existing test at `:373-392` covers only `session_state`, not `with_db`. Related: the registry lock at `crates/app/src/ops.rs:75` still maps to `InvalidErrorCode`, while the DB lock at `crates/app/src/ops.rs:84` is correct.

**15. The builder does not check that the database flavor matches the provider identity** — `crates/app/src/builder.rs:108-111` accepts `with_local_database(true)` with any factory. The dev composition root pairs a Local-identified factory with the local database (`crates/desktop/src/dev_local.rs:72`), but a fresh local DB paired with a Gdrive-identified factory — or a cloud DB with a Local factory — fails later as a generic DB constraint error rather than `app.provider.unsupported`. A build-time guard would make the strict profiles explicit.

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
- The dev mock uses direct filesystem I/O (`crates/provider-local/src/persist.rs:62-66`). It is accepted while dev-only, and release builds refuse to enable the `dev-local-provider` feature (`crates/desktop/src/main.rs:3-7`).
- UI gaps: no file timestamps, flagged-files list is session-only, no vault export/import, no password-at-every-launch control in the UI, no device identifier in session info, no CLI options, single window with no tray/background mode, and configuration warnings go to stderr (`crates/desktop/src/main.rs:80-87,104-112,134-137`). `password_at_launch` exists in the protocol DTO (`crates/protocol/src/dto.rs:115`) and query (`crates/app/src/queries.rs:138-140`) but is not surfaced as a UI setting.
- Upload encryption is chosen per batch before the command (`crates/ui-gpui/src/shell/transfers.rs:199-265`). Create folder, rename and move have no encryption override because those protocol commands carry no encryption field (`crates/protocol/src/command.rs:24-26`).
- Activity offers cooperative cancellation only for upload and download (`crates/ui-gpui/src/shell/dashboard_view.rs:103`, `crates/ui-gpui/src/shell/transfers.rs:329`). OAuth connect and reconnect cancellation is offered only on the waiting surface that started it (`crates/ui-gpui/src/shell/boot_flow.rs`, `crates/ui-gpui/src/shell/boot_render.rs`, `crates/ui-gpui/src/shell/accounts_view.rs`); it is not shown as a general Activity row.
- Native window close and the Linux title-bar close button are wired through one policy (`crates/ui-gpui/src/shell/close.rs:66`, `crates/ui-gpui/src/shell/mod.rs:306`), but headless tests can only invoke the policy directly; the real button remains part of manual testing.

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
- Misleading mock config comment and mock-named feature/config (issue 6) — `config.toml.example:60-63` now documents `[local]` as parsed but unused in normal builds, `crates/desktop/Cargo.toml:17` uses `dev-local-provider`, and `crates/app/src/config_file.rs:28,191-196` uses `local_authorize_delay_ms` and `local.authorize_delay_ms`.
- State decoder accepted trailing bytes (issue 3) — the active dev decoder `crates/provider-local/src/persist.rs:274-305` rejects trailing data; the legacy `decode` at `:251` is `#[cfg(test)]` only. A missing blob now skips only that object and reports it (`crates/provider-local/src/persist.rs:411-418`, `crates/provider-local/src/factory.rs:139-145`), and a corrupt or old-format state is reported instead of being silently discarded (`crates/provider-local/src/factory.rs:105-115`).
- Mock-named physical paths were migrated to local names — `crates/desktop/src/dev_local.rs:14-25` renames an existing `mock-provider` directory to `local-provider`, and `crates/provider-local/src/factory.rs:99-102` renames an existing `mock-state` file to `local-state`; both migrations are tested.
- Version-one dev metadata without upload sessions is still readable — `crates/provider-local/src/persist.rs:274-305` accepts both v1 and v2 metadata; v2 adds session records and a durable session counter, while v1 states restore accounts and objects with no sessions.
- Local upload sessions were lost on restart — `crates/provider-local/src/object_store.rs` now stages encrypted blobs, `crates/provider-local/src/persist.rs` stores session metadata, and `crates/provider-local/src/session.rs:201` promotes the staging blob on finish. An interrupted upload resumes at its confirmed offset; fault arms still do not survive a rebuild.
- Local downloads decrypted the whole blob for every chunk — `crates/provider-local/src/object_store.rs` now reads only the segments covering a plaintext range and `crates/provider-local/src/download.rs:109` uses it for every chunked store read.
- Local file bytes were stored inline in a whole-state blob — `crates/provider-local/src/object_store.rs` now keeps one encrypted UNFC container per file with an independent dev-only key file, `crates/provider-local/src/persist.rs` encodes metadata only, and object writes use atomic rename for crash-safe commits. Folders remain metadata-only.
- Development profile ran against the cloud database with a Gdrive-labelled provider — `crates/desktop/src/dev_local.rs:72` now selects the local database and `crates/provider-local/src/factory.rs:159` makes dev-built factories identify as `ProviderId::Local`. Test-built factories still identify as Gdrive (`crates/provider-local/src/factory.rs:56`) so they remain cloud stand-ins for the provider contract suite. The UI sends the active provider from `UiPorts` (`crates/ui-gpui/src/ports.rs:29-48`), selected by the desktop composition root at `crates/desktop/src/main.rs:75-79`. A dev database written before this change used the cloud schema and is rejected by `Database::open_local` with `db.schema.unsupported` (`crates/db/src/database.rs:94-109`); such a dev database must be deleted before using this build.

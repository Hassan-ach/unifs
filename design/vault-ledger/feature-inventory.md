# Unifs feature inventory

Source of truth: the current Rust core/app/protocol/types/provider/crypto/vault/sync code and tests. The existing `unifs-ui-gpui` layout, screens and styling were not used. Locations are `file:line` in the current tree. Frame names refer to the planned FigCraft frames in `unifs-desktop.figcraft`.

## 1. Session, startup and shell

| ID | User-facing capability or state | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| SYS-01 | First run with no vault; offer account connection and vault creation. | `crates/protocol/src/dto.rs:51-60`; `crates/app/src/queries/mod.rs:217-220` | `01 Welcome / no vault` |
| SYS-02 | Existing vault is locked; require password or recovery key before file data is available. | `crates/protocol/src/command.rs:14-17`; `crates/protocol/src/dto.rs:51-60` | `02 Locked vault / wrong password` |
| SYS-03 | Unlocked session; show vault, sync and account state persistently. | `crates/protocol/src/event.rs:49-70`; `crates/protocol/src/dto.rs:201-209` | All workspace frames; `17 Drive / populated` |
| SYS-04 | Vault locks; file work stops and the lock surface returns. | `crates/protocol/src/event.rs:63-70`; `crates/app/src/error.rs:48-51` | `02 Locked vault / wrong password`; `16 Sync paused for rotation` |
| SYS-05 | Wrong password is a recoverable validation error, not a generic failure. | `crates/app/src/error.rs:50-51,139-141,193-206` | `02 Locked vault / wrong password` |
| SYS-06 | Startup/config/runtime failures need a readable fatal surface with log/diagnostic path. | `crates/app/src/error.rs:32-43,131-136,207-210`; `crates/app/src/config_file.rs:96-188` | `48 Fatal startup error` |
| SYS-07 | Busy/closed/overflowed core communication must not look like an empty folder. | `crates/protocol/src/error.rs:198-257` | `50 Error catalog / provider and protocol` |
| SYS-08 | Persistent desktop shell: title bar, stable navigation, resizable work region, status bar, keyboard command path. | gpui-kit design requirement; shell data from `crates/protocol/src/dto.rs:25-34,51-60,201-209` | `Shell/Default`; `34 Minimum window / 1024x700` |

## 2. Accounts and Google Drive

| ID | User-facing capability or state | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| ACC-01 | List connected accounts with provider, email/display identifier, role, status, used and total capacity. | `crates/protocol/src/query.rs:14-22,36-40`; `crates/protocol/src/dto.rs:25-34`; `crates/app/src/queries/mod.rs:319-322` | `35 Accounts / overview` |
| ACC-02 | Connect Google Drive through one browser launch, `drive.file` scope, offline access, PKCE S256/state and loopback callback; default consent timeout is five minutes. | `crates/protocol/src/command.rs:11`; `crates/provider-gdrive/tests/authorize_success.rs:46-114`; `crates/oauth-kit/tests/timeout_and_cancel.rs:121-183` | `04 Connect account`; `05 OAuth waiting` |
| ACC-03 | Reconnect a disconnected account using its stored identity; while locked only an existing active account may reconnect, and identity must match. | `crates/protocol/src/command.rs:11`; `crates/app/src/accounts/mod.rs:207-224,324-480`; `crates/app/tests/bootstrap_restart_reconnect.rs:107-283` | `36 Reconnect account` |
| ACC-04 | Disconnect preserves the account/vault record but removes credentials; status is committed before credential deletion, so deletion failure is a partial-failure state. Disconnecting does not migrate file parts. | `crates/protocol/src/command.rs:12`; `crates/app/src/accounts/mod.rs:483-512`; `crates/app/src/files/mod.rs:33-43` | `37 Disconnect account / confirmation` |
| ACC-05 | Remove permanently; secondary data parts migrate to other accounts, while master removal moves vault/recovery objects and role but not file data. Confirmation must name scope and late-failure risk. | `crates/protocol/src/command.rs:13`; `crates/app/src/accounts/mod.rs:514-614`; `crates/app/src/master_move.rs:54-167`; `crates/app/src/migration/mod.rs:164-443` | `38 Remove account / confirmation`; `39 Master account / removal blocked` |
| ACC-06 | Roles are read-only Master/Secondary/Backup; first connected becomes Master, second Backup, later Secondary. Exactly one Master is valid; pre-vault restart ordering can change the future Master. | `crates/types/src/enums.rs:37-40`; `crates/app/src/vault_create.rs:151-170,289-328`; `crates/app/src/state/mod.rs:348-365` | `35 Accounts / overview`; `40 Master account missing` |
| ACC-07 | Account states are Active and Disconnected. | `crates/types/src/enums.rs:43-45`; `crates/protocol/src/event.rs:30-35` | `35 Accounts / overview`; `36 Reconnect account` |
| ACC-08 | Storage totals include recorded used, reserved and available bytes per account and aggregate; unknown capacity stays unknown, reservations are separate, and usage is refreshed on connect/reconnect rather than live per query. | `crates/protocol/src/dto.rs:90-104`; `crates/app/src/queries/mod.rs:324-354`; `crates/app/src/accounts/mod.rs:260-270,387-400` | `35 Accounts / overview`; `17 Drive / populated` |
| ACC-09 | Duplicate identity, missing master, missing credentials, unsupported provider, unavailable master move, insufficient migration space and corrupt source parts are distinct states. | `crates/app/src/error.rs:66-83,148-156,211-218`; `crates/app/tests/bootstrap_removal.rs:432-490`; `crates/app/tests/core_bus.rs:1936-2195` | `40 Master account missing`; `49 Error catalog / app and UI` |
| ACC-10 | Google Drive can be absent from configuration; connecting then reports “not configured” rather than failing silently. | `config.toml.example:53-58`; `crates/app/src/config_file.rs:278-304`; `crates/app/src/error.rs:34-37` | `47 Google Drive not configured` |
| ACC-11 | OAuth browser failure, rejected/expired credentials, user cancellation and rate/quota limits need explicit next actions. | `crates/provider-api/src/error.rs:140-180`; `crates/provider-gdrive/src/error_map.rs` | `05 OAuth waiting`; `09 OAuth cancelled / failed`; `41 Account / auth expired`; `50 Error catalog / provider and protocol` |

## 3. Vault creation, unlock and recovery

| ID | User-facing capability or state | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| VLT-01 | Create a vault with a password and an encryption default of Encrypted or Plain. | `crates/protocol/src/command.rs:14`; `crates/types/src/enums.rs:72-75` | `06 Create vault` |
| VLT-02 | Vault creation is a long operation with accepted/progress/completed/failed events. | `crates/protocol/src/event.rs:9-20`; `crates/protocol/src/result.rs:25-30` | `07 Creating vault`; `10 Vault creation / failed` |
| VLT-03 | Successful creation returns five recovery keys and 5/5 copies; keys must be shown and confirmed saved. Confirmation without a pending set fails. | `crates/protocol/src/result.rs:25-30`; `crates/app/tests/core_bus.rs:212-239,332-381`; `crates/app/src/queries/mod.rs:208-212` | `08 Recovery keys` |
| VLT-04 | Unlock with password; wrong password is `app.vault.invalid_password`, and successful unlock reports the method. | `crates/protocol/src/command.rs:15`; `crates/protocol/src/result.rs:7-11,31-37`; `crates/app/tests/core_bus.rs:252-266` | `02 Locked vault / wrong password` |
| VLT-05 | Unlock with a recovery key, set a new password, and receive a replacement five-key set that also needs confirmation. Input ignores case/dashes/whitespace and accepts O/I/L aliases. | `crates/protocol/src/command.rs:16`; `crates/protocol/src/result.rs:31-37`; `crates/app/tests/core_bus.rs:404-444`; `crates/crypto/tests/recovery_key_text.rs:15-100` | `03 Recovery unlock`; `11 Recovery unlock / key rejected`; `13 Replacement recovery keys` |
| VLT-06 | Recovery-key invalidity, missing/stale copies and incomplete recovery set are distinct states. | `crates/app/src/error.rs:58-65,142-147,193-206` | `11 Recovery unlock / key rejected`; `13 Replacement recovery keys`; `49 Error catalog / app and UI` |
| VLT-07 | Recovery status is copies present out of five; counting checks lookup names, not whether each copy is decryptable/current, so copy must say “present”, not “verified”. | `crates/protocol/src/dto.rs:106-110`; `crates/protocol/src/event.rs:43-47`; `crates/app/src/queries/mod.rs:208-212`; `crates/app/src/vault_recovery.rs:27-46` | `10 Security overview` |
| VLT-08 | Vault-not-found, vault-exists, corrupt vault, creation failure and envelope conflict need separate copy and recovery. | `crates/app/src/error.rs:44-57,137-143,207-226` | `07 Creating vault`; `10 Vault creation / failed`; `49 Error catalog / app and UI` |
| VLT-09 | Password plus all five recovery keys lost is permanently unrecoverable; copy must say so before key confirmation. | `KNOWN_ISSUES.md:64`; `crates/app/src/vault_recovery.rs` | `08 Recovery keys` |
| VLT-10 | Recovery-key one-time use is enforced by deleting copies after confirmation; used copies can persist in provider history until then. | `KNOWN_ISSUES.md:63`; `crates/app/src/vault_recovery.rs:252-255` | `10 Security overview`; `13 Replacement recovery keys` |

## 4. Security operations

| ID | User-facing capability or state | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| SEC-01 | Change password with current and new password; only the envelope wrap changes, while vault/file keys and recovery copies remain. No app-level password strength policy exists. | `crates/protocol/src/command.rs:17`; `crates/protocol/src/result.rs:38-40`; `crates/app/src/vault_recovery.rs:93-172`; `crates/app/src/commands.rs:29-62` | `11 Change password` |
| SEC-02 | Regenerate all recovery keys with password confirmation; old and new sets can both work until the new set is confirmed, then previous lookup IDs are deleted. | `crates/protocol/src/command.rs:18-19`; `crates/protocol/src/result.rs:41-44`; `crates/app/src/vault_recovery.rs:174-279` | `12 Regenerate recovery keys / warning`; `13 Replacement recovery keys` |
| SEC-03 | Rotate the Vault Key with password confirmation; sync pauses for other devices, key version/envelope revision advance, and five replacement recovery keys return. | `crates/protocol/src/command.rs:20`; `crates/protocol/src/result.rs:45-50`; `crates/app/src/vault_rotation.rs:127-421`; `crates/protocol/src/dto.rs:202-209` | `14 Rotate vault key / warning`; `15 Rotation progress`; `16 Sync paused for rotation` |
| SEC-04 | File Keys cannot be rotated in this release; existing file keys/objects are unchanged. Current rotation source deletes old snapshots/change records, contradicting the older `KNOWN_ISSUES.md:62` wording that old snapshots remain readable. | `crates/app/src/vault_rotation.rs:241-252,280-313`; `KNOWN_ISSUES.md:62` | `14 Rotate vault key / warning` |
| SEC-05 | Security overview shows locked/unlocked, encryption default, Vault Key version and recovery-copy health where supplied. | `crates/protocol/src/dto.rs:51-60,106-116`; `crates/protocol/src/result.rs:45-50` | `10 Security overview` |
| SEC-06 | Destructive security actions require explicit object/consequence copy and cannot be triggered by a single ordinary click. | gpui-kit destructive-action rule; commands above | `12 Regenerate recovery keys / warning`; `14 Rotate vault key / warning`; `26 Delete / confirmation`; `38 Remove account / confirmation` |

## 5. Drive, files and search

| ID | User-facing capability or state | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| DRV-01 | Root/folder listing shows direct children sorted by name then node ID; pending/deleting nodes are hidden and flagged nodes remain. | `crates/protocol/src/query.rs:11-28`; `crates/app/src/queries/mod.rs:250-267`; `crates/db/src/records/nodes.rs:228-241` | `17 Drive / populated`; `18 Drive / empty`; `19 Drive / loading` |
| DRV-02 | File/folder identity, original size, stored size, encryption, part count and thumbnail availability are visible; there are no timestamps in the DTO. | `crates/protocol/src/dto.rs:11-23`; `crates/app/src/queries/mod.rs:158-188`; `KNOWN_ISSUES.md:76` | `17 Drive / populated`; `21 File detail` |
| DRV-03 | Search is case-insensitive prefix-token matching with a default limit of 100; no kind/status/MIME filters or boolean syntax are exposed. Empty and over-limit states need copy. | `crates/protocol/src/query.rs:16,30-34`; `crates/app/src/queries/mod.rs:295-317`; `crates/db/tests/micro_search.rs:57-149` | `20 Search / results`; `54 Search / no matches`; `49 Error catalog / app and UI` |
| DRV-04 | Thumbnail query returns image bytes or no image; pending/deleting/non-file nodes are rejected. | `crates/protocol/src/query.rs:21,41-46`; `crates/app/src/queries/mod.rs:239-248` | `21 File detail` |
| DRV-05 | File detail exposes MIME type, key version, provider/app hashes, media dimensions/duration and flagged reason. | `crates/protocol/src/dto.rs:63-88`; `crates/app/src/queries/mod.rs:269-293` | `21 File detail` |
| DRV-06 | Create a virtual folder under a parent using the current encryption default; no provider folder is created. | `crates/protocol/src/command.rs:23`; `crates/protocol/src/result.rs:60-62`; `crates/app/src/files/mod.rs:154-179` | `23 Create folder` |
| DRV-07 | Rename a non-root node; names are NFC, 1–255 scalars, no slash/backslash/control characters; exact sibling duplicates conflict and same-name is a no-op. | `crates/protocol/src/command.rs:24`; `crates/protocol/src/result.rs:63-65`; `crates/types/src/records/node.rs:106-118`; `crates/vfs/tests/name_rules.rs:10-51` | `24 Rename` |
| DRV-08 | Move a non-root node to a folder; self/descendant/file targets and duplicate destination names are rejected; same-parent is a no-op. | `crates/protocol/src/command.rs:25`; `crates/protocol/src/result.rs:66-68`; `crates/vfs/tests/move.rs:24-117` | `25 Move` |
| DRV-09 | Delete is recursive, requests permanent provider deletion and has no recycle bin; root is protected. Permission-denied deletion can be treated as not-found/success, so confirmation must not guarantee provider-side removal. | `crates/protocol/src/command.rs:26`; `crates/protocol/src/result.rs:69-71`; `crates/app/src/files/mod.rs:216-304`; `crates/provider-gdrive/src/provider/mod.rs:353-358`; `KNOWN_ISSUES.md:72` | `26 Delete / confirmation` |
| DRV-10 | Upload selected local files sequentially with optional per-upload encryption override; no directory recursion or replacement. Earlier files can commit before a later failure. | `crates/protocol/src/command.rs:21`; `crates/protocol/src/result.rs:51-54`; `crates/app/src/files/mod.rs:306-573` | `27 Upload files`; `28 Upload / progress`; `29 Upload / partial failure` |
| DRV-11 | Download to a chosen destination with stored-byte progress and integrity verification; destination is untouched until final rename and overwrite policy is platform-defined. | `crates/protocol/src/command.rs:22`; `crates/protocol/src/result.rs:55-58`; `crates/app/src/files/mod.rs:575-689` | `30 Download / progress`; `43 Activity / failed operation` |
| DRV-12 | File states include Complete, Flagged, Deleting and Pending. | `crates/types/src/enums.rs:47-60` | `17 Drive / populated`; `19 Drive / loading`; `22 File detail / flagged` |
| DRV-13 | Integrity flags: provider checksum mismatch, provider size mismatch, provider modified, provider object missing, authentication failed. `ProviderObjectMissing` is declared but not emitted by the current app mapping. | `crates/protocol/src/dto.rs:70-77`; `crates/protocol/src/event.rs:37-41`; `crates/app/src/progress.rs:90-98` | `22 File detail / flagged`; `41 Account / auth expired`; `52 Sync state contract coverage` |
| DRV-14 | No automatic resolution, repair, trust or clear-flag command exists; detection occurs on use, not on a schedule, and a later successful download does not clear the flag. | `KNOWN_ISSUES.md:66`; `crates/app/src/files/mod.rs:583-590,665-678` | `22 File detail / flagged` |
| DRV-15 | No file timestamps in current UI DTO; do not invent a modified-date column. | `KNOWN_ISSUES.md:76`; `crates/protocol/src/dto.rs:11-23` | `17 Drive / populated`; `21 File detail` |
| DRV-16 | File/folder not found, wrong node kind, flagged file, local read/write and query limit errors need contextual recovery. | `crates/app/src/error.rs:84-109,157-170,219-227` | `24 Rename`; `25 Move`; `49 Error catalog / app and UI`; `51 Error catalog / engine namespaces` |

## 6. Sync, integrity and placement

| ID | User-facing capability or state | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| SYN-01 | Sync contract declares Idle, Polling, Committing, PausedForRotation, Offline and Conflict; production emitters found use only Idle, PausedForRotation and Conflict. Poll failures are log-only. | `crates/protocol/src/dto.rs:201-209`; `crates/protocol/src/event.rs:23-28`; `crates/app/src/sync_flow.rs:56-128`; `crates/app/src/sync_task.rs:35-39` | `16 Sync paused for rotation`; `33 Sync conflict`; `52 Sync state contract coverage` |
| SYN-02 | Show last synced revision and pending local change count when supplied; pending count reflects live registry mutations, not durable journals or hidden nodes. | `crates/protocol/src/event.rs:23-28`; `crates/app/src/ops.rs:240-253` | `17 Drive / populated`; `42 Activity / overview` |
| SYN-03 | Placement/storage quota insufficiency is distinct from provider quota and explains available space. | `crates/app/src/error.rs:343-346`; `crates/storage/src` | `31 Quota exceeded`; `51 Error catalog / engine namespaces` |
| SYN-04 | Provider rate limiting and daily limit expose retry-after when known. | `crates/provider-api/src/error.rs:148-159`; `crates/protocol/src/error.rs:125-134`; `KNOWN_ISSUES.md:41` | `32 Rate limited`; `50 Error catalog / provider and protocol` |
| SYN-05 | Rebase conflict, paused sync and stale key are distinct states. | `crates/app/src/error.rs:102-107,163-168,213-218` | `16 Sync paused for rotation`; `33 Sync conflict`; `49 Error catalog / app and UI` |
| SYN-06 | First release has no redundancy; losing an account can lose its files. | `KNOWN_ISSUES.md:67` | `35 Accounts / overview`; `38 Remove account / confirmation` |
| SYN-07 | Provider-visible metadata and plain-file limitations must be stated honestly in encryption choices. | `KNOWN_ISSUES.md:68-70` | `06 Create vault`; `27 Upload files`; `46 Settings` |

## 7. Operations, progress and cancellation

| ID | User-facing capability or state | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| OPS-01 | Operation list includes every command kind with Pending, Running, Completed, Failed and Cancelled state. | `crates/protocol/src/dto.rs:132-199`; `crates/app/src/queries/mod.rs:213-216` | `42 Activity / overview`; `45 Activity / empty` |
| OPS-02 | Request lifecycle is Accepted → Progress → Completed/Failed; progress units are Bytes, Items and Steps. | `crates/protocol/src/event.rs:9-20`; `crates/protocol/src/dto.rs:118-130` | `07 Creating vault`; `15 Rotation progress`; `28 Upload / progress`; `30 Download / progress` |
| OPS-03 | Cancel by request ID; queued work stops, but active provider calls and delete/vault/key side effects can continue. Unknown/finished/cancelled are distinct outcomes. | `crates/protocol/src/command.rs:28`; `crates/protocol/src/result.rs:75-77`; `crates/app/src/error.rs:96-101`; `crates/app/src/ops.rs:158-220` | `28 Upload / progress`; `30 Download / progress`; `44 Cancel operation` |
| OPS-04 | Long operations prevent duplicate submission and preserve context; operation state has no Paused value. | `crates/app/src/error.rs:80-81,215-217`; `crates/protocol/src/dto.rs:179-186`; gpui-kit form rule | `07 Creating vault`; `11 Change password`; `12 Regenerate recovery keys / warning`; `14 Rotate vault key / warning`; `27 Upload files`; `42 Activity / overview` |
| OPS-05 | Multi-file upload can partially succeed while the command fails without returning the successful subset; UI must say earlier files may already be present and offer Refresh, not claim a full rollback. | `crates/app/src/files/mod.rs:335-476,566-572`; `crates/protocol/src/event.rs:9-20` | `29 Upload / partial failure`; `43 Activity / failed operation` |

## 8. Settings and configuration

| ID | User-facing capability or state | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| CFG-01 | Read and change the vault encryption default. | `crates/protocol/src/query.rs:17`; `crates/protocol/src/dto.rs:112-116`; `crates/protocol/src/command.rs:27` | `46 Settings` |
| CFG-02 | `password_at_launch` is reported in settings but has no command/UI control in this release; show read-only only if surfaced. | `crates/protocol/src/dto.rs:112-116`; `crates/app/src/queries/mod.rs:356-364`; `KNOWN_ISSUES.md:76` | `46 Settings` |
| CFG-03 | Config file is optional; missing file/key and unknown keys use defaults; invalid values fall back with warnings. | `config.toml.example:8-9`; `crates/app/src/config_file.rs:96-188` | `46 Settings`; `48 Fatal startup error` |
| CFG-04 | Advanced tunables exist only in `config.toml` (Argon2, container, transport, placement, sync, orphan, compaction, compression, thumbnail, bus, vault limits); no runtime editor exists. | `config.toml.example:11-51`; `crates/app/src/config_file.rs:42-63` | `46 Settings` |
| CFG-05 | Config warnings currently go to stderr, not the UI; do not imply an in-app warning center exists. | `KNOWN_ISSUES.md:76`; `crates/desktop/src/main.rs:80-87,104-112,134-137` | `48 Fatal startup error` |
| CFG-06 | Google Drive OAuth client identity is configurable and fixed for the account/build; never show or edit secrets in the UI. | `config.toml.example:53-58`; `KNOWN_ISSUES.md:73` | `46 Settings`; `47 Google Drive not configured` |

## 9. Error catalog requirements

The UI must map stable `ErrorCode` + `ErrorKind` to a human message and recovery action, never display a raw code as the only explanation. Kinds are Transient, RateLimited, AuthExpired, QuotaExceeded, NotFound, Integrity, Conflict, UserActionRequired and Bug (`crates/types/src/error.rs:3-15`). Error context can carry account/node/vault/request IDs, field, retry-after and count (`crates/protocol/src/error.rs:125-182`).

| ID | Error family | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| ERR-01 | App configuration/runtime: `app.config.provider`, `app.config.gdrive`, `app.config.gdrive_missing`, `app.config.bus`, `app.runtime.start`, `app.database.unavailable`, `app.error.code_invalid`. | `crates/app/src/error.rs:32-43,112-113,131-136,171,189-210` | `47 Google Drive not configured`; `48 Fatal startup error`; `49 Error catalog / app and UI` |
| ERR-02 | Vault/envelope/recovery: `app.vault.*`, `app.envelope.conflict`, `app.recovery.*`. | `crates/app/src/error.rs:44-65,137-147,193-226` | `02 Locked vault / wrong password`; `07 Creating vault`; `10 Vault creation / failed`; `11 Recovery unlock / key rejected`; `49 Error catalog / app and UI` |
| ERR-03 | Account: `app.account.*`, `app.provider.unsupported`. | `crates/app/src/error.rs:66-83,148-156,193-218` | `35 Accounts / overview`; `36 Reconnect account`; `37 Disconnect account / confirmation`; `38 Remove account / confirmation`; `39 Master account / removal blocked`; `40 Master account missing`; `41 Account / auth expired`; `49 Error catalog / app and UI` |
| ERR-04 | Operation/sync/query/browser: `app.operation.*`, `app.sync.*`, `app.query.limit`, `app.browser.open`. | `crates/app/src/error.rs:80-81,96-111,155-171,203-218` | `05 OAuth waiting`; `20 Search / results`; `33 Sync conflict`; `42 Activity / overview`; `43 Activity / failed operation`; `44 Cancel operation`; `45 Activity / empty`; `49 Error catalog / app and UI` |
| ERR-05 | File/node: `app.file.*`, `app.node.*`. | `crates/app/src/error.rs:84-95,157-162,219-227` | `21 File detail`; `22 File detail / flagged`; `26 Delete / confirmation`; `27 Upload files`; `28 Upload / progress`; `29 Upload / partial failure`; `30 Download / progress`; `49 Error catalog / app and UI` |
| ERR-06 | Provider contract and Google Drive failures, including auth, quota, rate limit, not found, transient, cancellation and provider-internal failures. | `crates/provider-api/src/error.rs:82-181`; `crates/provider-gdrive/src/error_map.rs` | `05 OAuth waiting`; `09 OAuth cancelled / failed`; `31 Quota exceeded`; `32 Rate limited`; `41 Account / auth expired`; `50 Error catalog / provider and protocol` |
| ERR-07 | Storage, vault, crypto, sync, VFS, media, credential-store, support and database stable codes passed through the app boundary. | `crates/app/src/error.rs:6-31,116-130,175-188`; domain error modules | `51 Error catalog / engine namespaces` |
| ERR-08 | Protocol bus/validation/overflow errors. | `crates/protocol/src/error.rs:198-257` | `50 Error catalog / provider and protocol` |
| ERR-09 | UI-local transient errors: request-ID exhaustion, file-dialog failure and clock failure. | `crates/ui-gpui/src/error.rs:5-30`; `crates/ui-gpui/src/catalog.rs:197-207` | `49 Error catalog / app and UI` |
| ERR-10 | Message precedence is specific code → engine namespace → error kind; unknown future codes still need a readable fallback. | `crates/ui-gpui/src/catalog.rs:83-87,212-251`; `crates/ui-gpui/src/catalog.rs:326-343` | `49 Error catalog / app and UI` |
| ERR-11 | User-triggered VFS mistakes (root protection, non-folder target, self/descendant move, invalid name) are currently classified Bug/Integrity and need product copy rather than an internal-error tone. | `crates/vfs/src/error.rs:76-97`; `crates/app/src/error.rs:175-188` | `24 Rename`; `25 Move`; `49 Error catalog / app and UI`; `51 Error catalog / engine namespaces` |

## 10. Test-guaranteed interaction details

- Folder create → rename → move → recursive delete is covered end to end; root rename/move/delete is rejected (`crates/app/tests/core_bus.rs:493-532`; `crates/vfs/tests/rename.rs:57-67`; `crates/vfs/tests/move.rs:82-104`; `crates/vfs/tests/delete.rs:57-67`).
- Plain and encrypted upload/download round trips preserve exact bytes; `encryption: None` inherits the persisted default and an explicit mode overrides it (`crates/app/tests/core_bus.rs:612-750`).
- A failed download removes the temporary file and leaves no partial destination; a flagged download removes the temp file and marks the node Flagged (`crates/app/tests/core_bus.rs:655-685,2606-2631`; `crates/app/src/files/mod.rs:653-688`).
- Search preserves query text, returns node summaries, and DB tests pin case-insensitive prefix-token behavior (`crates/protocol/tests/query_messages.rs:163-177`; `crates/db/tests/micro_search.rs:57-149`).
- Thumbnail query returns cached JPEG bytes or `None`; folder/unknown nodes are errors (`crates/app/tests/core_bus.rs:534-610`). Desktop does not inject a video decoder, so video thumbnails are not promised (`crates/desktop/src/main.rs:119-143`; `crates/app/src/builder/mod.rs:63,158-161`).
- Cancellation of queued work succeeds immediately; the target later becomes Cancelled. Unknown and finished targets have separate errors (`crates/app/tests/core_bus.rs:786-798,1103-1139`; `crates/app/src/ops.rs:315-374`).
- Request IDs are identity-only idempotency keys; a new retry must use a new ID and reruns the command (`crates/protocol/tests/idempotency.rs:43-63`; `crates/app/src/ops.rs:70-95`).
- Global-event overflow can skip updates and reports the skipped count; UI must re-query rather than assume a complete event history (`crates/protocol/tests/bus_endpoints.rs:83-170`).
- Recovery unlock returns a replacement five-key set; used/regenerated-old keys fail as missing/stale; confirmation without a pending set fails (`crates/app/tests/core_bus.rs:268-381,404-444`).
- Removing a secondary migrates its parts and preserves downloads; removing the master moves vault/recovery metadata but not file parts; removing the only master fails with `app.account.master_move_unavailable` (`crates/app/tests/bootstrap_removal.rs:8-97,432-490`; `crates/app/tests/core_bus.rs:1936-2195`).
- Poll gaps can emit Conflict; a stale session after foreign key rotation fails with `app.sync.stale_key` until unlock refreshes it (`crates/app/tests/commit_verification.rs:326-389,704-735`).

## 11. Known limitations that constrain the design

- No file timestamps, persistent flagged-file list, vault export/import, password-at-every-launch UI control, device identifier, CLI surface, tray/background mode or in-app config-warning center (`KNOWN_ISSUES.md:76`).
- No recycle bin; delete is permanent (`KNOWN_ISSUES.md:72`).
- No automatic integrity resolution or scheduled integrity scan (`KNOWN_ISSUES.md:66`).
- No redundancy in v1; five recovery copies are key copies, not redundant vault copies (`KNOWN_ISSUES.md:67`).
- Plain files expose contents to the provider; split files cannot be opened directly in the provider and cloud objects do not use real file names (`KNOWN_ISSUES.md:68`).
- Providers can observe sizes, timing and traffic patterns (`KNOWN_ISSUES.md:69`).
- A compromised unlocked device is out of scope (`KNOWN_ISSUES.md:70`).
- Interrupted dev-local uploads are not durable across restarts; dev-only, not a release-provider claim (`KNOWN_ISSUES.md:53`).

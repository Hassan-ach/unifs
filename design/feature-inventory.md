# Unifs feature inventory

Source of truth: current Rust core/app/protocol/types/provider/crypto/vault/sync code and tests. The existing `unifs-ui-gpui` layout, screens and styling were not used.

Citations were refreshed against repository `936f3c55e43344fd9f67ecdb4aa8ff6b2575dd6f`. Modularized areas are cited by directory because individual source files moved after this inventory was first written. Frame names refer to the active Terrazzo FigCraft frames in `unifs-desktop.figcraft`.

## 1. Session, startup and shell

| ID | Capability or state | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| SYS-01 | First run with no vault; connect an account and create a vault. | `crates/protocol/src/dto.rs`, `crates/app/src/queries/` | `01 Welcome / no vault` |
| SYS-02 | Locked vault requires password or recovery key. | `crates/protocol/src/command.rs`, `crates/protocol/src/dto.rs` | `02 Locked vault / wrong password` |
| SYS-03 | Unlocked session shows vault, sync and account state. | `crates/protocol/src/event.rs`, `crates/protocol/src/dto.rs` | Workspace frames |
| SYS-04 | No runtime Lock command or production `VaultLocked` emitter; locked is startup/policy state. | `crates/protocol/src/command.rs`, `crates/protocol/src/event.rs` | `02` |
| SYS-05 | Wrong password is a field-level recoverable error. | `crates/app/src/error.rs` | `02` |
| SYS-06 | Startup/config/runtime failures need a fatal surface with diagnostics. | `crates/app/src/error.rs`, `crates/app/src/config_file.rs` | `48 Fatal startup error` |
| SYS-07 | Busy/closed/overflowed communication must not look like an empty folder. | `crates/protocol/src/error.rs` | `50` (reference) |
| SYS-08 | Persistent shell with title bar, navigation, resizable content and status bar. | `crates/protocol/src/dto.rs`, gpui-kit design contract | `Shell/Default`, `34 Minimum window` |

## 2. Accounts and Google Drive

| ID | Capability or state | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| ACC-01 | Account list with provider, identity, role, status, used/total capacity. | `crates/protocol/src/query.rs`, `crates/protocol/src/dto.rs`, `crates/app/src/queries/` | `35` |
| ACC-02 | Google OAuth with drive.file scope, offline access, PKCE and configurable timeout. | `crates/protocol/src/command.rs`, `crates/app/src/accounts/`, `crates/oauth-kit/` | `04`, `05` |
| ACC-03 | Reconnect checks identity only for locked repair; unlocked reconnect can update stored identity and quota. | `crates/app/src/accounts/connect.rs`, `crates/app/tests/bootstrap_restart_reconnect.rs` | `36` |
| ACC-04 | Disconnect keeps record, removes credentials, commits status first; no part migration. | `crates/app/src/accounts/`, `crates/app/src/files/` | `37` |
| ACC-05 | Remove migrates secondary parts; Master removal moves vault/recovery metadata and role but not file data and does not verify existing target content. | `crates/app/src/accounts/`, `crates/app/src/master_move.rs`, `crates/app/src/migration/` | `38`, `39`, `40` |
| ACC-06 | Roles are read-only Master/Backup/Secondary by connection order. | `crates/types/src/enums.rs`, `crates/app/src/vault_create.rs` | `35`, `40` |
| ACC-07 | Account states are Active and Disconnected. | `crates/types/src/enums.rs`, `crates/protocol/src/event.rs` | `35`, `36` |
| ACC-08 | Storage stats include recorded used/reserved/available bytes; unknown capacity stays unknown and usage is not live per query. | `crates/protocol/src/dto.rs`, `crates/app/src/queries/` | `35`, `17` |
| ACC-09 | Duplicate identity, missing master, missing credentials, unsupported provider, unavailable move, low space and corrupt parts are distinct errors. | `crates/app/src/error.rs`, `crates/app/tests/` | `40`, `49` reference |
| ACC-10 | Google Drive can be absent from configuration. | `config.toml.example`, `crates/app/src/config_file.rs` | `47` |
| ACC-11 | OAuth cancellation, expired credentials and rate/quota limits need next actions. | `crates/provider-api/src/error.rs`, `crates/provider-gdrive/src/error_map.rs` | `05`, `09`, `41` |

## 3. Vault creation, unlock and recovery

| ID | Capability or state | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| VLT-01 | Create vault with password and Encrypted/Plain default. | `crates/protocol/src/command.rs`, `crates/types/src/enums.rs` | `06` |
| VLT-02 | Creation emits Accepted/Progress/Completed/Failed. | `crates/protocol/src/event.rs`, `crates/protocol/src/result.rs` | `07`, `10` |
| VLT-03 | Creation returns five keys with no replacement journal; UI acknowledges with `Done` and does not send confirmation. | `crates/app/src/vault_create.rs`, `crates/app/src/vault_recovery.rs` | `08` |
| VLT-04 | Password unlock reports method; wrong password is a field error. | `crates/protocol/src/command.rs`, `crates/app/src/vault_flow.rs` | `02` |
| VLT-05 | Recovery unlock returns a replacement five-key set requiring confirmation; parser ignores case/dashes/whitespace and accepts O/I/L aliases. | `crates/app/src/vault_flow.rs`, `crates/app/src/vault_recovery.rs`, `crates/crypto/tests/` | `03`, `11`, `13` |
| VLT-06 | Invalid key, missing/stale copy and incomplete set are distinct. | `crates/app/src/error.rs` | `11`, `13` |
| VLT-07 | Recovery status counts lookup names, not decryptable/current copies; say “copies present”. | `crates/protocol/src/dto.rs`, `crates/app/src/vault_recovery.rs` | `10` |
| VLT-08 | Vault/existence/corruption/envelope conflicts need separate copy. | `crates/app/src/error.rs` | `07`, `10` |
| VLT-09 | Password plus all five keys lost is permanently unrecoverable. | `KNOWN_ISSUES.md`, `crates/crypto/` | `08`, `13`, `16b` |
| VLT-10 | One-time use is enforced by deleting copies during confirmation; used copies can persist in provider history until then. | `crates/app/src/vault_recovery.rs` | `10`, `13` |
| VLT-11 | Confirmation deletes previous lookup IDs sequentially and can be partial if a later deletion fails. | `crates/app/src/vault_recovery.rs` | `13` |
| VLT-12 | Pending replacement has no bus-visible resume state; W0h is an approval gate. | `crates/app/src/recovery/`, `crates/app/src/builder/` | Plan W0h |

## 4. Security operations

| ID | Capability or state | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| SEC-01 | Password change wraps the envelope only; no strength policy. | `crates/app/src/vault_recovery.rs`, `crates/app/src/commands.rs` | `11` |
| SEC-02 | Regeneration creates a pending replacement; old and new sets can both work until confirmation begins. | `crates/app/src/vault_recovery.rs` | `12`, `13` |
| SEC-03 | Rotation prunes old recovery copies, uploads new ones and returns keys with no confirmation gate. | `crates/app/src/vault_rotation.rs` | `14`, `15`, `16`, `16b` |
| SEC-04 | File Keys cannot rotate; old metadata history is removed by current rotation. | `crates/app/src/vault_rotation.rs` | `14` |
| SEC-05 | Security overview shows lock state, encryption default, key version and copies present. | `crates/protocol/src/dto.rs`, `crates/protocol/src/result.rs` | `10` |
| SEC-06 | Destructive actions need explicit object/consequence copy. | Protocol commands, design guide | `12`, `14`, `26`, `38` |

## 5. Drive, files and search

| ID | Capability or state | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| DRV-01 | Folder listing shows direct children sorted by name then ID; hidden pending/deleting nodes. | `crates/protocol/src/query.rs`, `crates/app/src/queries/` | `17`, `18`, `19` |
| DRV-02 | Identity, sizes, encryption, parts and thumbnail availability; no timestamps in DTO. | `crates/protocol/src/dto.rs`, `crates/app/src/queries/` | `17`, `21` |
| DRV-03 | Case-insensitive prefix-token search with default limit 100 and no filters. | `crates/protocol/src/query.rs`, `crates/app/src/queries/`, `crates/db/tests/` | `20`, `54` |
| DRV-04 | Thumbnail query returns image bytes or none; pending/deleting/non-file rejected. | `crates/app/src/queries/` | `21` |
| DRV-05 | File detail exposes MIME, key version, hashes, media metadata and session-only flagged reason. | `crates/protocol/src/dto.rs`, `crates/app/src/queries/` | `21`, `22` |
| DRV-06 | Virtual folder creation; no provider folder. | `crates/app/src/files/` | `23` |
| DRV-07 | Rename validates NFC, length and characters; sibling conflicts and same-name no-op. | `crates/types/src/`, `crates/vfs/src/` | `24` |
| DRV-08 | Move rejects self/descendant/file targets and duplicate names; same-parent no-op. | `crates/vfs/src/` | `25` |
| DRV-09 | Recursive delete requests provider deletion without recycle bin; provider may retain objects. | `crates/app/src/files/`, `crates/provider-gdrive/src/`, `crates/storage/src/` | `26` |
| DRV-10 | Upload is sequential with optional encryption override; earlier files can commit before a later failure. | `crates/protocol/src/command.rs`, `crates/app/src/files/upload.rs` | `27`, `28`, `29` |
| DRV-11 | Download to chosen destination with stored-byte progress; temp file removed on failure. | `crates/app/src/files/download.rs` | `30` |
| DRV-12 | File states Complete, Flagged, Deleting and Pending. | `crates/types/src/enums.rs` | `17`, `19`, `22` |
| DRV-13 | Integrity reasons include checksum/size mismatch, modified, missing and authentication failed; some are declared-only. | `crates/protocol/src/dto.rs`, `crates/app/src/progress.rs` | `22` |
| DRV-14 | No repair/clear-flag command; later download does not clear a flag. | `crates/app/src/files/`, `KNOWN_ISSUES.md` | `22` |
| DRV-15 | No timestamp DTO; do not invent a date column. | `crates/protocol/src/dto.rs` | `17`, `21` |
| DRV-16 | Not-found, wrong kind, flagged, local I/O and query-limit errors need contextual recovery. | `crates/app/src/error.rs` | `24`, `25`, `49` reference |

## 6. Sync, integrity and placement

| ID | Capability or state | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| SYN-01 | Contract declares Idle, Polling, Committing, PausedForRotation, Offline and Conflict; production emitters use Idle/Paused/Conflict. | `crates/protocol/src/dto.rs`, `crates/app/src/sync_flow.rs` | `16`, `33`, `52` reference |
| SYN-02 | Last synced revision and pending change count come from live registry mutations. | `crates/protocol/src/event.rs`, `crates/app/src/ops.rs` | `17`, `42` |
| SYN-03 | Placement quota is distinct from provider quota; exact required/available bytes are not in `ErrorDto`. | `crates/storage/src/error.rs`, `crates/app/src/error.rs`, `crates/protocol/src/error.rs` | `31` |
| SYN-04 | Provider rate limit exposes numeric retry-after when known; no scheduled retry. | `crates/provider-api/src/error.rs`, `crates/protocol/src/error.rs` | `32` |
| SYN-05 | Rebase conflict, paused sync and stale key are distinct. | `crates/app/src/error.rs` | `16`, `33` |
| SYN-06 | No redundancy in v1; losing an account can lose its files. | `KNOWN_ISSUES.md` | `35`, `38` |
| SYN-07 | Provider metadata and plaintext-file limitations must be stated. | `KNOWN_ISSUES.md` | `06`, `27`, `46` |

## 7. Operations, progress and cancellation

| ID | Capability or state | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| OPS-01 | Operation list with Pending/Running/Completed/Failed/Cancelled from `GetOperations`. | `crates/protocol/src/dto.rs`, `crates/app/src/queries/` | `42`, `45` |
| OPS-02 | Accepted → Progress → Completed/Failed; bytes, items and steps. Upload emits item count or per-file bytes, not aggregate batch bytes. | `crates/protocol/src/event.rs`, `crates/app/src/files/upload.rs`, `crates/app/src/progress.rs` | `07`, `15`, `28`, `30` |
| OPS-03 | Cancel by request ID; upload/download and pending OAuth cancel are supported. Vault/key/delete side effects are not safe to cancel. | `crates/app/src/ops.rs`, `crates/app/src/accounts/connect.rs` | `28`, `30`, `44`, `05` |
| OPS-04 | Long operations prevent duplicate submission; no Paused state. | `crates/app/src/error.rs`, `crates/protocol/src/dto.rs` | `07`, `11`, `12`, `14`, `27`, `42` |
| OPS-05 | Upload can partially succeed while command fails without returning successful subset. | `crates/app/src/files/upload.rs` | `29`, `43` |
| OPS-06 | Request-stream closure without terminal event means outcome unknown. | `crates/app/src/dispatch.rs`, `crates/protocol/src/bus.rs` | Plan W0c |

## 8. Settings and configuration

| ID | Capability or state | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| CFG-01 | Read and change encryption default; frame uses explicit Save. | `crates/protocol/src/command.rs`, `crates/app/src/files/` | `46` |
| CFG-02 | `password_at_launch` is reported but has no command/UI setter. | `crates/protocol/src/dto.rs`, `crates/app/src/queries/` | `46` |
| CFG-03 | Config file optional; invalid values fall back with stderr warnings. | `crates/app/src/config_file.rs` | `46`, `48` |
| CFG-04 | Advanced tunables exist only in config.toml. | `config.toml.example`, `crates/app/src/config_file.rs` | `46` |
| CFG-05 | Config warnings are not on the bus; no in-app warning center. | `crates/desktop/src/main.rs` | `48` |
| CFG-06 | OAuth client identity is configurable and never shown/edited in UI. | `config.toml.example`, `KNOWN_ISSUES.md` | `46`, `47` |

## 9. Error catalog requirements

The UI maps stable `ErrorCode` + `ErrorKind` to a human message and command-aware next action, never a raw code alone. Kinds are Transient, RateLimited, AuthExpired, QuotaExceeded, NotFound, Integrity, Conflict, UserActionRequired and Bug (`crates/types/src/error.rs`). Context can carry account/node/vault/request IDs, field, retry-after and count (`crates/protocol/src/error.rs`).

| ID | Error family | Code source | Designed frame(s) |
| --- | --- | --- | --- |
| ERR-01 | App config/runtime errors. | `crates/app/src/error.rs`, `crates/app/src/config_file.rs` | `47`, `48`, `49` reference |
| ERR-02 | Vault/envelope/recovery errors. | `crates/app/src/error.rs` | `02`, `07`, `10`, `11`, `49` |
| ERR-03 | Account errors. | `crates/app/src/error.rs` | `35`–`41`, `49` |
| ERR-04 | Operation/sync/query/browser errors. | `crates/app/src/error.rs` | `05`, `20`, `33`, `42`–`45`, `49` |
| ERR-05 | File/node errors. | `crates/app/src/error.rs` | `21`, `22`, `26`–`30`, `49` |
| ERR-06 | Provider and Google Drive errors. | `crates/provider-api/src/error.rs`, `crates/provider-gdrive/src/error_map.rs` | `05`, `09`, `31`, `32`, `41` |
| ERR-07 | Engine namespace fallback codes. | Domain error modules | `51` reference |
| ERR-08 | Protocol bus/validation/overflow errors. | `crates/protocol/src/error.rs` | `50` reference |
| ERR-09 | UI-local errors: identifiers, dialogs, clock. | `crates/ui-gpui/src/error.rs`, `crates/ui-gpui/src/catalog.rs` | `49` reference |
| ERR-10 | Specific code → namespace → kind precedence. | `crates/ui-gpui/src/catalog.rs` | `49` reference |
| ERR-11 | VFS user mistakes are classified Bug/Integrity and need product copy. | `crates/vfs/src/`, `crates/app/src/error.rs` | `24`, `25`, `49` |

## 10. Test-guaranteed interaction details

- Folder create → rename → move → recursive delete is covered end to end; root is protected (`crates/app/tests/`).
- Plain and encrypted upload/download round trips preserve bytes; `None` inherits the persisted default (`crates/app/tests/core_bus/`).
- Failed download removes temp file; flagged download removes temp and flags node (`crates/app/src/files/download.rs`).
- Search preserves text and prefix-token behavior (`crates/protocol/tests/`, `crates/db/tests/`).
- Thumbnail query returns cached JPEG bytes or none; no video decoder is injected (`crates/app/src/queries/`, `crates/desktop/src/`).
- Cancellation of queued work succeeds; unknown/finished targets are separate errors (`crates/app/src/ops.rs`).
- New request IDs rerun commands; reused IDs replay existing operations (`crates/protocol/tests/`, `crates/app/src/ops.rs`).
- Global overflow can skip updates; UI re-queries (`crates/protocol/tests/`).
- Recovery unlock returns replacement keys; old keys fail after confirmation (`crates/app/tests/core_bus/`).
- Removing master moves metadata but not file parts; removing only master fails (`crates/app/tests/`).
- Foreign rotation produces stale-key errors until unlock refreshes session (`crates/app/tests/commit_verification.rs`).

## 11. Known limitations constraining the design

- No timestamps, persistent flagged list, vault export/import, password-at-launch control, device identifier, CLI, tray/background mode or in-app config-warning center.
- No recycle bin; delete is permanent.
- No automatic integrity resolution or scheduled integrity scan.
- No redundancy; five recovery copies are key copies, not vault copies.
- Plain files expose contents to the provider; split files cannot be opened directly in the provider.
- Compromised unlocked device is out of scope.
- Pending recovery handoff has no bus-visible state or resume path; W0h is required before release.
- Master target-content verification and keyring persistence failure are release gates.

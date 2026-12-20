# Security

Prefix `SEC`. 4 entries: 1 high, 2 medium, 1 low.

---

### SEC-02 · HIGH · partial · E2
**TCP WebSocket endpoint is unauthenticated and has no Origin check**

- **Where:** `crates/ipc/src/tcp_server.rs:21-80`, wired at `crates/daemon/src/main.rs:61-71`
- **Evidence:** `TcpServer::run` calls `accept_async(stream)` and then `serve_connection(ws, handle)` with no credential or Origin validation. The legacy `UiToCore::Auth { token }` envelope is explicitly ignored (`crates/ipc/src/connection/client.rs:190-193`). The command surface includes `DownloadFile { destination }` (arbitrary filesystem write), `UploadFiles { paths }` (arbitrary file read/exfiltration), `Delete`, `ChangePassword` and `UnlockVault`. The Unix socket is protected by `0600` permissions (`crates/ipc/src/socket.rs:38-39`); the TCP endpoint has no equivalent. Browsers permit cross-origin WebSocket connections, so a malicious page can reach `ws://127.0.0.1:<port>` while `--ws-listen` is enabled; binding non-loopback exposes it to the network.
- **Verify:** integration test that connects to the TCP listener with no credentials and submits a command, asserting it is dispatched today (and rejected after the fix).
- **Fix:** require a per-daemon bearer token (written to a user-only-readable file, sent in the first envelope), validate `Origin`, and default the bind address to loopback with an explicit warning when overridden.
- **Owner decision (2026-12-17):** deprioritized. The TCP endpoint is not used yet because the browser client is still being implemented; revisit before shipping the browser client.
- **Remaining (2026-12-20):** the Origin allowlist and loopback-by-default bind were added (`crates/ipc/src/tcp_server.rs:97-115`, `crates/daemon/src/main.rs:30-34`). Authentication is still absent: any Origin-less local client can dispatch commands. Still out of scope per the owner decision.
- **Confirmed by:** two independent reviewers (daemon/desktop quality, core quality).

---

### SEC-03 · MEDIUM · partial · E2
**Data dir, SQLite DB and decrypted thumbnail cache are created with default (umask) permissions**

- **Where:** `crates/app/src/bootstrap.rs:48-52`, `crates/app/src/ports.rs:87-96`, `crates/app/src/commit.rs:60-69`
- **Evidence:** `create_dir_all(data_dir)` and the SQLite file and thumbnail cache inherit umask (typically `0755`/`0644`). The cache contains decrypted inline thumbnails of user media and the DB contains vault metadata; on multi-user machines any local user can read them. The IPC socket is correctly `0600`, so file permissions are inconsistent with the project's own threat model.
- **Verify:** integration test that bootstraps a data dir and asserts Unix mode `0o700` for directories and `0o600` for files; today `stat -c %a` reports the umask defaults.
- **Fix:** create with `DirBuilderExt::mode(0o700)` / `OpenOptionsExt::mode(0o600)` (or `chmod` after creation on Unix).
- **Remaining (2026-12-20):** the data directory is now 0700 and the SQLite DB 0600, with a test (`crates/app/src/bootstrap.rs:46-57`, `crates/db/src/database/lifecycle.rs:18,32,155-165`, `crates/daemon/src/tests.rs:52-65`). Thumbnail cache files are still written with umask defaults inside the 0700 directory (`crates/app/src/ports.rs:93,97`).

---

### SEC-05 · MEDIUM · open · E2
**UI keeps passwords and recovery keys in plain `String` signals**

- **Where:** `crates/ui-nsh/src/components/settings/context.rs:18-22`, `crates/ui-nsh/src/components/settings/actions.rs:94,147`, `crates/ui-nsh/src/components/settings/recovery.rs:126,158`
- **Evidence:** `current_password`, `new_password`, `vault_password` and `pending_keys: Signal<Option<Vec<String>>>` are plain strings. `actions.rs:94` copies recovery keys out of `SecretString` into plain `String`s, and `:147` clears them only on a successful save. Closing the dialog via "Later" (`recovery.rs:126,158`) leaves the keys in memory indefinitely.
- **Fix:** hold `Zeroizing<String>`/`SecretString` in the signals and clear `pending_keys` when the dialog closes.
- **Cross-ref:** MEM-10.

---

### SEC-06 · LOW · open · E2
**Sensitive buffers that are not zeroized on drop**

- **Where:** `crates/crypto/src/secret.rs:69-73` (`SecretBytes::into_vec` escapes zeroize-on-drop; currently unused), `crates/crypto/src/container/streaming.rs:12` (`ContainerEncoder.pending` holds plaintext with no `ZeroizeOnDrop`), `crates/storage/src/download/mod.rs:42-48,62-89` (`DownloadOutcome.plaintext`, `VecSink`), `crates/storage/src/download/window.rs:42-59`, `crates/vault/src/stored.rs:97-99,163-164` (`compressed`/`logical` vault plaintext).
- **Evidence:** these values are decrypted plaintext or key material held in ordinary `Vec<u8>`/`String` buffers; dropping them leaves the bytes in freed memory.
- **Fix:** derive `ZeroizeOnDrop` on encoder state, wrap decode intermediates in `Zeroizing`, write plaintext straight to the sink/file, and remove or change `into_vec` to return `Zeroizing<Vec<u8>>`.
